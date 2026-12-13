import unittest

from tara_booking import (ApprovalRequired, BadRequest, BookingConfig, BookingTools, CapExceeded, DraftStateError, FeatureDisabled,
                          OutcomeUnknown, PaymentDeclined, PriceChanged, RateLimited, ServerError, TargetNotAllowed, TransportError, Unavailable,
                          WritesDisabled)
from tara_booking.sanitize import contains_card_number
from tests.helpers import FakePayment, FakeProvider, PM, approve, book, make


class Base(unittest.TestCase):
    def setUp(self):
        self.t, self.prov, self.gate, self.clock, self.pay, self.sleeps = make()
        self.prov.add(oid="h1")

    def draft(self, oid="h1", **kw):
        kw.setdefault("payment_method_ref", PM)
        return self.t.draft_booking("fake", oid, **kw)

    def apply(self, d):
        return self.t.apply_draft(d["draft_id"], approve(self.t, self.gate, d))

    def spent(self):
        return self.t.ledger.spent_today()


class TestGatesAndApproval(Base):
    def test_switches(self):
        t, prov, gate, *_ = make(writes_enabled=False)
        prov.add(oid="h1")
        d = t.draft_booking("fake", "h1", payment_method_ref=PM)
        with self.assertRaises(WritesDisabled):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"]))
        t.cfg.enabled = False
        with self.assertRaises(FeatureDisabled):
            t.apply_draft(d["draft_id"], "x")
        self.assertEqual(prov.n("book"), 0)

    def test_no_or_bad_approval(self):
        d = self.draft()
        for tok in (None, "", "appr_nope", 5):
            with self.assertRaises(ApprovalRequired):
                self.t.apply_draft(d["draft_id"], tok)
        self.assertEqual((self.prov.n("book"), self.pay.calls, self.spent()), (0, [], 0))

    def test_approver_must_return_literal_true(self):
        d = self.draft()
        for val in ("yes", 1, [1], {"ok": 1}, None, False):
            self.t.cfg.approver = lambda *a, v=val: v
            with self.assertRaises(ApprovalRequired):
                self.t.apply_draft(d["draft_id"], "anything")
        def boom(*a):
            raise RuntimeError("x")
        self.t.cfg.approver = boom
        with self.assertRaises(ApprovalRequired):
            self.t.apply_draft(d["draft_id"], "anything")
        self.t.cfg.approver = None
        with self.assertRaises(ApprovalRequired):
            self.t.apply_draft(d["draft_id"], "anything")
        self.assertEqual(self.prov.n("book"), 0)

    def test_approval_expires_after_600s_and_is_single_use(self):
        d = self.draft()
        tok = approve(self.t, self.gate, d)
        self.clock.t += 601
        with self.assertRaises(ApprovalRequired):
            self.t.apply_draft(d["draft_id"], tok)
        tok = approve(self.t, self.gate, d)
        self.t.apply_draft(d["draft_id"], tok)
        d2 = self.draft(allow_duplicate=True)
        with self.assertRaises(ApprovalRequired):          # the used token cannot approve another draft
            self.t.apply_draft(d2["draft_id"], tok)

    def test_token_for_other_draft_or_price_refused(self):
        a, b = self.draft(), self.draft()
        with self.assertRaises(ApprovalRequired):
            self.t.apply_draft(b["draft_id"], approve(self.t, self.gate, a))
        self.assertEqual(self.prov.n("book"), 0)

    def test_cap_lowered_after_draft_does_not_burn_the_token(self):
        d = self.draft()
        tok = approve(self.t, self.gate, d)
        self.t.cfg.per_booking_cap_minor = 10000
        with self.assertRaises(CapExceeded):
            self.t.apply_draft(d["draft_id"], tok)
        self.t.cfg.per_booking_cap_minor = 50000
        self.assertEqual(self.t.apply_draft(d["draft_id"], tok)["status"], "done")

    def test_provider_allow_list_rechecked(self):
        d = self.draft()
        self.t.cfg.allowed_providers = frozenset()
        with self.assertRaises(TargetNotAllowed):
            self.apply(d)
        self.assertEqual(self.prov.n("book"), 0)


class TestSuccess(Base):
    def test_book_with_online_payment(self):
        d = self.draft(notes="window seat")
        res = self.apply(d)
        self.assertEqual((res["status"], res["action"], res["replayed"]), ("done", "book", False))
        self.assertTrue(res["untrusted"])
        b = res["booking"]
        self.assertEqual((b["status"], b["total_minor"], b["total"]), ("confirmed", 22500, "USD 225.00"))
        key = d["payload"]["idempotency_key"]
        self.assertEqual(self.pay.calls, [(22500, "USD", d["draft_id"], key + "-pay", PM)])
        self.assertEqual(self.prov.last_book["payment_ref"], "auth_FAKE1")
        self.assertEqual(res["spent_today_minor"], 22500)
        self.assertEqual(res["calendar_draft"]["kind"], "calendar_event_draft")
        self.assertEqual(res["calendar_draft"]["send_updates"], "none")
        self.assertEqual(self.t.list_bookings()["count"], 1)
        self.assertEqual(self.t.ledger.get_op(key)["state"], "done")

    def test_no_card_data_stored_anywhere(self):
        d = self.draft(notes="no card here")
        res = self.apply(d)
        blob = repr(self.t.ledger.get_op(d["payload"]["idempotency_key"])) + repr(self.t.ledger.list_bookings()) + repr(res) + repr(d)
        self.assertFalse(contains_card_number(blob))
        self.assertNotIn("auth_FAKE1", repr(res))            # opaque payment auth ref is not shown to the model

    def test_at_venue_and_free_need_no_payment(self):
        t, prov, gate, _c, pay, _s = make(payment=None)
        prov.add(oid="v", mode="at_venue")
        prov.add(oid="f", base=0, taxes=0, fees=0, mode="none", start="2026-12-22T15:00:00Z", end="2026-12-22T16:00:00Z")
        d, r1 = book(t, gate, "v")
        d, r2 = book(t, gate, "f")
        self.assertEqual((r1["booking"]["status"], r2["booking"]["status"]), ("confirmed", "confirmed"))
        self.assertEqual(t.ledger.spent_today(), 22500)

    def test_hold_then_book_uses_hold(self):
        h = self.t.draft_hold("fake", "h1")
        hres = self.apply(h)
        hid = hres["booking"]["booking_id"]
        self.assertEqual((hres["booking"]["status"], hres["calendar_draft"], self.spent()), ("held", None, 0))
        self.assertTrue(hres["booking"]["hold_expires"])
        d = self.draft(hold_id=hid)
        res = self.apply(d)
        self.assertEqual(res["booking"]["booking_id"], hid)
        self.assertEqual(res["booking"]["status"], "confirmed")
        self.assertEqual(self.prov.last_book["hold_ref"], "H-" + h["payload"]["idempotency_key"])
        self.assertEqual(self.t.list_bookings()["count"], 1)


class TestIdempotency(Base):
    def test_reapplying_same_draft_is_a_replay(self):
        d = self.draft()
        first = self.apply(d)
        again = self.t.apply_draft(d["draft_id"], None)
        self.assertTrue(again["replayed"])
        self.assertEqual(again["booking"]["booking_id"], first["booking"]["booking_id"])
        self.assertEqual((self.prov.n("book"), len(self.pay.calls), self.spent()), (1, 1, 22500))

    def test_ledger_replay_after_restart_of_draft_state(self):
        d = self.draft()
        self.apply(d)
        live = self.t.drafts.get(d["draft_id"])
        live.state, live.result = "failed", None            # simulate lost in-memory draft state
        res = self.apply(d)
        self.assertTrue(res["replayed"])
        self.assertEqual((self.prov.n("book"), len(self.pay.calls)), (1, 1))

    def test_same_key_second_draft_cannot_double_book(self):
        a = self.draft(idempotency_key="same-key-0001")
        self.apply(a)
        b = self.draft(idempotency_key="same-key-0001", allow_duplicate=True)
        with self.assertRaises(BadRequest):
            self.apply(b)
        self.assertEqual(self.prov.n("book"), 1)

    def test_blocked_while_sending(self):
        d = self.draft()
        key = d["payload"]["idempotency_key"]
        tok = approve(self.t, self.gate, d)
        self.t.ledger.reserve(key, d["draft_id"], d["payload_sha256"], "book", "fake", "t", d["payload"]["booking_id"], 22500, 80000)
        with self.assertRaises(OutcomeUnknown):
            self.t.apply_draft(d["draft_id"], tok)
        self.assertEqual(self.prov.n("book"), 0)


class TestPriceReconfirmation(Base):
    def test_price_up_blocks_and_requires_new_draft(self):
        d = self.draft()
        tok = approve(self.t, self.gate, d)
        self.prov.offers["h1"]["fees_minor"] = 1000
        with self.assertRaises(PriceChanged) as cm:
            self.t.apply_draft(d["draft_id"], tok)
        self.assertEqual(cm.exception.details, {"draft_amount_minor": 22500, "current_amount_minor": 23000})
        self.assertEqual((self.prov.n("book"), self.pay.calls, self.spent()), (0, [], 0))
        self.assertEqual(self.t.drafts.get(d["draft_id"]).state, "price_changed")
        with self.assertRaises(DraftStateError):
            self.apply(d)                                            # dead even with a fresh approval
        d2 = self.draft()
        self.assertEqual(d2["summary"]["total"], "USD 230.00")
        with self.assertRaises(ApprovalRequired):
            self.t.apply_draft(d2["draft_id"], tok)                  # old approval never covers the new price
        self.assertEqual(self.apply(d2)["booking"]["total"], "USD 230.00")

    def test_price_drop_also_needs_reconfirmation(self):
        d = self.draft()
        self.prov.offers["h1"]["base_minor"] = 10000
        with self.assertRaises(PriceChanged):
            self.apply(d)
        self.assertEqual(self.prov.n("book"), 0)

    def test_policy_or_time_change_needs_reconfirmation(self):
        d = self.draft()
        self.prov.offers["h1"]["cancellation"] = {"non_refundable": True}
        with self.assertRaises(PriceChanged):
            self.apply(d)
        self.prov.offers["h1"]["cancellation"] = d["payload"]["offer"]["cancellation"]
        d = self.draft()
        self.prov.offers["h1"]["start"] = "2026-12-20T16:00:00Z"
        self.prov.offers["h1"]["end"] = "2026-12-20T18:00:00Z"
        with self.assertRaises(PriceChanged):
            self.apply(d)
        self.assertEqual(self.prov.n("book"), 0)

    def test_expiry_field_alone_does_not_trigger(self):
        d = self.draft()
        self.prov.offers["h1"]["expires"] = "2026-12-14T00:00:00Z"
        self.assertEqual(self.apply(d)["status"], "done")

    def test_offer_vanished_is_a_clean_failure_and_retryable(self):
        d = self.draft()
        saved = self.prov.offers.pop("h1")
        with self.assertRaises(Unavailable):
            self.apply(d)
        self.assertEqual((self.spent(), self.prov.n("book"), self.pay.calls), (0, 0, []))
        self.prov.offers["h1"] = saved
        self.assertEqual(self.apply(d)["status"], "done")

    def test_requote_failure_never_books(self):
        d = self.draft()
        self.prov.fail["quote"] = [ServerError("a"), ServerError("b"), ServerError("c")]
        with self.assertRaises(ServerError):
            self.apply(d)
        self.assertEqual((self.prov.n("book"), self.spent()), (0, 0))


class TestCaps(Base):
    def test_daily_cap_race_between_two_drafts(self):
        t, prov, gate, *_ = make(daily_cap_minor=40000)
        prov.add(oid="a")
        prov.add(oid="b", start="2026-12-21T15:00:00Z", end="2026-12-21T16:00:00Z")
        da = t.draft_booking("fake", "a", payment_method_ref=PM)
        db = t.draft_booking("fake", "b", payment_method_ref=PM)
        t.apply_draft(da["draft_id"], approve(t, gate, da))
        with self.assertRaises(CapExceeded):
            t.apply_draft(db["draft_id"], approve(t, gate, db))
        self.assertEqual((prov.n("book"), t.ledger.spent_today()), (1, 22500))

    def test_unknown_outcome_keeps_spend_reserved(self):
        self.prov.fail["book"] = TransportError("timeout")
        with self.assertRaises(OutcomeUnknown):
            self.apply(self.draft())
        self.assertEqual(self.spent(), 22500)


class TestFailures(Base):
    def test_uncertain_errors_become_unknown_and_are_never_retried(self):
        for exc in (TransportError("timeout"), ServerError("503"), RuntimeError("boom")):
            t, prov, gate, _c, pay, sleeps = make()
            prov.add(oid="h1")
            prov.fail["book"] = exc
            d = t.draft_booking("fake", "h1", payment_method_ref=PM)
            tok = gate.grant(d["draft_id"], d["payload_sha256"])
            with self.assertRaises(OutcomeUnknown) as cm:
                t.apply_draft(d["draft_id"], tok)
            self.assertTrue(cm.exception.uncertain)
            self.assertEqual(prov.n("book"), 1)
            self.assertEqual((pay.voids, sleeps, t.list_bookings()["count"]), ([], [], 0))     # not voided, not retried
            self.assertEqual(t.drafts.get(d["draft_id"]).state, "unknown")
            self.assertEqual(t.ledger.get_op(d["payload"]["idempotency_key"])["state"], "unknown")
            with self.assertRaises(DraftStateError):
                t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"]))
            self.assertEqual(prov.n("book"), 1)
            self.assertEqual(t.spend_status()["unresolved_operations"], 1)

    def test_definite_failure_voids_payment_releases_spend_and_allows_new_approval(self):
        self.prov.fail["book"] = BadRequest("rejected")
        d = self.draft()
        with self.assertRaises(BadRequest):
            self.apply(d)
        self.assertEqual((self.pay.voids, self.spent(), self.prov.n("book")), (["auth_FAKE1"], 0, 1))
        self.assertEqual(self.t.drafts.get(d["draft_id"]).state, "failed")
        self.prov.fail.clear()
        res = self.apply(d)                                          # needs (and got) a NEW approval
        self.assertEqual(res["status"], "done")

    def test_rate_limited_write_is_not_auto_retried(self):
        self.prov.fail["book"] = RateLimited("slow", retry_after=12)
        with self.assertRaises(RateLimited) as cm:
            self.apply(self.draft())
        self.assertEqual((cm.exception.retry_after, self.prov.n("book"), self.sleeps), (12, 1, []))

    def test_void_failure_is_recorded(self):
        class BadVoid(FakePayment):
            def void(self, *a):
                raise RuntimeError("void down")
        t, prov, gate, *_ = make(payment=BadVoid())
        prov.add(oid="h1")
        prov.fail["book"] = BadRequest("no")
        d = t.draft_booking("fake", "h1", payment_method_ref=PM)
        with self.assertRaises(BadRequest):
            t.apply_draft(d["draft_id"], approve(t, gate, d))
        self.assertIn("void FAILED", t.ledger.get_op(d["payload"]["idempotency_key"])["detail"])

    def test_payment_declined_never_books(self):
        t, prov, gate, *_ = make(payment=FakePayment(result={"status": "declined"}))
        prov.add(oid="h1")
        d = t.draft_booking("fake", "h1", payment_method_ref=PM)
        with self.assertRaises(PaymentDeclined):
            t.apply_draft(d["draft_id"], approve(t, gate, d))
        self.assertEqual((prov.n("book"), t.ledger.spent_today()), (0, 0))

    def test_payment_uncertain_never_books_and_is_unknown(self):
        for pay in (FakePayment(result={"status": "unknown"}), FakePayment(result={"status": "authorized"}),
                    FakePayment(exc=RuntimeError("net")), FakePayment(exc=TransportError("net")), FakePayment(result="weird")):
            t, prov, gate, *_ = make(payment=pay)
            prov.add(oid="h1")
            d = t.draft_booking("fake", "h1", payment_method_ref=PM)
            with self.assertRaises(OutcomeUnknown):
                t.apply_draft(d["draft_id"], approve(t, gate, d))
            self.assertEqual((prov.n("book"), t.ledger.spent_today()), (0, 22500))

    def test_malformed_success_reply_is_unknown(self):
        for reply in ({"status": "confirmed"}, {"provider_ref": "X", "status": "weird"}, {"provider_ref": "", "status": "confirmed"}, "ok"):
            t, prov, gate, *_ = make()
            prov.add(oid="h1")
            prov.reply["book"] = reply
            d = t.draft_booking("fake", "h1", payment_method_ref=PM)
            with self.assertRaises(OutcomeUnknown):
                t.apply_draft(d["draft_id"], approve(t, gate, d))
            self.assertEqual(t.list_bookings()["count"], 0)

    def test_ledger_write_failure_after_success_is_unknown(self):
        d = self.draft()
        tok = approve(self.t, self.gate, d)
        orig = self.t.ledger.put_booking
        def boom(b):
            raise RuntimeError("disk full")
        self.t.ledger.put_booking = boom
        with self.assertRaises(OutcomeUnknown):
            self.t.apply_draft(d["draft_id"], tok)
        self.t.ledger.put_booking = orig
        self.assertEqual(self.prov.n("book"), 1)


class TestReconcile(Base):
    def unknown(self, commit):
        self.prov.fail["book"] = TransportError("timeout")
        self.prov.commit_on_fail = commit
        d = self.draft()
        with self.assertRaises(OutcomeUnknown):
            self.apply(d)
        return d

    def test_provider_has_it(self):
        d = self.unknown(True)
        r = self.t.reconcile(d["draft_id"])
        self.assertEqual((r["status"], r["resolved"]), ("done", True))
        self.assertEqual(self.t.list_bookings()["count"], 1)
        self.assertEqual((self.prov.n("book"), self.prov.n("lookup"), self.spent()), (1, 1, 22500))
        self.assertEqual(self.t.drafts.get(d["draft_id"]).state, "done")
        self.assertEqual(self.t.reconcile(d["draft_id"])["status"], "done")

    def test_provider_authoritatively_has_nothing(self):
        d = self.unknown(False)
        r = self.t.reconcile(d["draft_id"])
        self.assertEqual((r["status"], r["resolved"]), ("failed", True))
        self.assertEqual((self.spent(), self.pay.voids, self.prov.n("book")), (0, ["auth_FAKE1"], 1))
        self.prov.fail.clear()
        self.assertEqual(self.apply(d)["status"], "done")            # deliberate re-approval, same idempotency key

    def test_not_authoritative_stays_unknown(self):
        d = self.unknown(False)
        self.prov.authoritative = False
        r = self.t.reconcile(d["draft_id"])
        self.assertEqual((r["status"], r["resolved"]), ("unknown", False))
        self.assertEqual(self.spent(), 22500)

    def test_lookup_error_stays_unknown(self):
        from tara_booking import AccessDenied
        d = self.unknown(True)
        self.prov.fail["lookup"] = AccessDenied("no")
        r = self.t.reconcile(d["draft_id"])
        self.assertEqual((r["status"], r["lookup_error"]), ("unknown", "access_denied"))

    def test_nothing_to_reconcile(self):
        d = self.draft()
        self.assertEqual(self.t.reconcile(d["draft_id"])["status"], "no_operation")


class TestReconcileAfterRestart(Base):
    def test_reconcile_by_key_with_fresh_draft_store(self):
        from tara_booking import BookingTools, DraftStore
        self.prov.fail["book"] = TransportError("timeout")
        self.prov.commit_on_fail = True
        d = self.draft()
        with self.assertRaises(OutcomeUnknown):
            self.apply(d)
        key = d["payload"]["idempotency_key"]
        t2 = BookingTools(self.t.cfg, {"fake": self.prov}, ledger=self.t.ledger, drafts=DraftStore(clock=self.clock), payment=self.pay,
                          clock=self.clock)
        with self.assertRaises(ValueError):
            t2.reconcile()
        with self.assertRaises(ValueError):
            t2.reconcile(d["draft_id"], key)
        with self.assertRaises(ValueError):
            t2.reconcile(idempotency_key="bad key!")
        self.assertEqual(t2.reconcile(idempotency_key="idem_" + "0" * 24)["status"], "no_operation")
        r = t2.reconcile(idempotency_key=key)
        self.assertEqual((r["status"], r["resolved"]), ("done", True))
        self.assertEqual(t2.list_bookings()["count"], 1)
        self.assertEqual(self.prov.n("book"), 1)
        self.assertEqual(t2.reconcile(idempotency_key=key)["status"], "done")

    def test_reconcile_by_key_without_stored_payload(self):
        d = self.draft()
        key = d["payload"]["idempotency_key"]
        self.t.ledger.reserve(key, d["draft_id"], d["payload_sha256"], "book", "fake", "t", "bkg_000000000001", 1, 80000)
        r = self.t.reconcile(idempotency_key=key)
        self.assertFalse(r["resolved"])
        self.assertIn("no stored payload", r["note"])
