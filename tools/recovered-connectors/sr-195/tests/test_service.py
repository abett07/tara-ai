import os
import tempfile
import threading
import unittest
from decimal import Decimal

from tara_checkout import (ApprovalRequired, CheckoutConfig, CheckoutService, DraftStateError, DuplicateOrder, FeatureDisabled,
                           KillSwitchEngaged, LimitExceeded, MerchantNotAllowed, NotFound, Observation, OutcomeUnknown,
                           PaymentFailed, PaymentResult, PriceMismatch, WritesDisabled)
from tests.helpers import M, Clock, Env, items

U1 = "https://alpha-shop.example/p/1"


class FlowTests(unittest.TestCase):
    def test_disabled_and_writes_disabled(self):
        e = Env(enabled=False)
        for fn in (lambda: e.svc.create_draft(M, "USD", items()), e.svc.info, lambda: e.svc.apply("x", "y")):
            with self.assertRaises(FeatureDisabled):
                fn()
        e = Env(writes=False)
        d = e.draft()
        with self.assertRaises(WritesDisabled):
            e.svc.apply(d["order_id"], e.approve(d))
        self.assertEqual(e.provider.calls, [])
        self.assertEqual(e.svc.store.get(d["order_id"]).state, "draft")

    def test_draft_changes_nothing_and_previews_everything(self):
        e = Env()
        d = e.draft()
        self.assertEqual((d["state"], e.provider.calls), ("draft", []))
        p = d["preview"]
        self.assertEqual((p["subtotal"], p["tax"], p["shipping"], p["total"], p["currency"], p["merchant"]),
                         ("20.00", "1.60", "5.00", "26.60", "USD", M))
        self.assertEqual(p["return_policy"], "30 days")
        self.assertEqual(p["source_url"], U1)
        self.assertEqual(p["items"][0]["qty"], 2)
        self.assertEqual(d["payload_sha256"], p["order_hash"])
        self.assertEqual(e.svc.preview(d["order_id"])["preview"], p)

    def test_successful_purchase_and_receipt(self):
        e = Env()
        d, r = e.buy()
        self.assertEqual(r["state"], "succeeded")
        rc = r["receipt"]
        self.assertEqual((rc["total"], rc["currency"], rc["merchant"], rc["return_policy"], rc["source_url"]),
                         ("26.60", "USD", M, "30 days", U1))
        self.assertTrue(rc["provider_ref"].startswith("mock_"))
        self.assertEqual(e.svc.get_receipt(d["order_id"]), rc)
        self.assertEqual((e.provider.charges, len(e.provider.calls)), (1, 1))
        req = e.provider.calls[0]
        self.assertEqual((req["amount"], req["currency"], req["merchant"], req["payment_ref"]), ("26.60", "USD", M, "default"))
        self.assertEqual(req["idempotency_key"], d["preview"]["idempotency_key"])
        self.assertEqual(e.verifier.calls, [U1])
        self.assertEqual([x["event"] for x in e.svc.order_log(d["order_id"])["events"]], ["drafted", "charging", "succeeded"])

    def test_apply_twice_charges_once(self):
        e = Env()
        d, r = e.buy()
        again = e.svc.apply(d["order_id"], e.approve(d))
        self.assertTrue(again["already_applied"])
        self.assertEqual(again["receipt"], r["receipt"])
        self.assertEqual((e.provider.charges, len(e.provider.calls)), (1, 1))

    def test_same_idempotency_key_returns_same_order_never_a_second_one(self):
        e = Env()
        d1 = e.draft(idempotency_key="my-key-0001")
        d2 = e.draft(idempotency_key="my-key-0001")
        self.assertEqual(d1["order_id"], d2["order_id"])
        e.svc.apply(d1["order_id"], e.approve(d1))
        d3 = e.draft(idempotency_key="my-key-0001")
        self.assertEqual(d3["state"], "succeeded")
        self.assertEqual(e.provider.charges, 1)
        with self.assertRaises(DuplicateOrder):
            e.draft(idempotency_key="my-key-0001", shipping="9.00")

    def test_default_idempotency_keys_are_unique(self):
        e = Env()
        keys = {e.svc.create_draft(M, "USD", items())["preview"]["idempotency_key"] for _ in range(5)}
        self.assertEqual(len(keys), 5)

    def test_approval_is_mandatory_and_literal_true(self):
        e = Env()
        d = e.draft()
        for tok in (None, "", "appr_bogus", 1, True):
            with self.assertRaises(ApprovalRequired):
                e.svc.apply(d["order_id"], tok)
        for truthy in ("yes", 1, [1], {"ok": 1}, "True", None):
            e.svc.approver = lambda *a, t=truthy: t
            with self.assertRaises(ApprovalRequired, msg=repr(truthy)):
                e.svc.apply(d["order_id"], "x")
        e.svc.approver = lambda *a: (_ for _ in ()).throw(RuntimeError("ui crashed"))
        with self.assertRaises(ApprovalRequired):
            e.svc.apply(d["order_id"], "x")
        e.svc.approver = None
        with self.assertRaises(ApprovalRequired):
            e.svc.apply(d["order_id"], "x")
        self.assertEqual((e.provider.calls, e.svc.store.get(d["order_id"]).state), ([], "draft"))

    def test_approval_for_another_order_or_wrong_total_is_refused(self):
        e = Env()
        a, b = e.draft(), e.draft(shipping="6.00")
        with self.assertRaises(ApprovalRequired):
            e.svc.apply(b["order_id"], e.approve(a))
        bad = e.gate.grant(b["order_id"], b["payload_sha256"], "1.00")
        with self.assertRaises(ApprovalRequired):
            e.svc.apply(b["order_id"], bad)
        bad = e.gate.grant(b["order_id"], "f" * 64, b["preview"]["total"])
        with self.assertRaises(ApprovalRequired):
            e.svc.apply(b["order_id"], bad)
        self.assertEqual(e.provider.calls, [])
        self.assertEqual(e.svc.apply(b["order_id"], e.approve(b))["state"], "succeeded")

    def test_price_change_refuses_and_does_not_burn_the_approval(self):
        e = Env()
        d = e.draft()
        tok = e.approve(d)
        e.verifier.set(U1, Observation(Decimal("12.00"), "USD", True, "Alpha"))
        with self.assertRaises(PriceMismatch) as c:
            e.svc.apply(d["order_id"], tok)
        self.assertIn("item 1", str(c.exception))
        self.assertEqual((e.provider.calls, e.svc.store.get(d["order_id"]).state), ([], "draft"))
        self.assertIn("verify_failed", [x["event"] for x in e.svc.order_log(d["order_id"])["events"]])
        e.verifier.over.clear()
        self.assertEqual(e.svc.apply(d["order_id"], tok)["state"], "succeeded")

    def test_no_verifier_or_provider_means_no_purchase(self):
        e = Env(verifier=False)
        d = e.draft()
        with self.assertRaises(PriceMismatch):
            e.svc.apply(d["order_id"], e.approve(d))
        e = Env()
        e.svc.provider = None
        d = e.draft()
        with self.assertRaises(FeatureDisabled):
            e.svc.apply(d["order_id"], e.approve(d))

    def test_kill_switch(self):
        e = Env()
        d = e.draft()
        tok = e.approve(d)
        e.svc.kill_switch("test")
        with self.assertRaises(KillSwitchEngaged):
            e.svc.apply(d["order_id"], tok)
        self.assertEqual((e.provider.calls, e.verifier.calls), ([], []))
        e.svc.kill.release(confirm=True)
        self.assertEqual(e.svc.apply(d["order_id"], tok)["state"], "succeeded")

    def test_kill_switch_file_and_midflight_engage(self):
        with tempfile.TemporaryDirectory() as dd:
            p = os.path.join(dd, "kill")
            e = Env(kill_path=p)
            d = e.draft()
            tok = e.approve(d)
            open(p, "w").close()
            with self.assertRaises(KillSwitchEngaged):
                e.svc.apply(d["order_id"], tok)
            os.remove(p)
            e.verifier.set(U1, lambda: None)

            def flip(item, order):                      # human hits the switch while prices are being re-verified
                open(p, "w").close()
                return Observation(item.unit_price, "USD", True, item.seller)
            e.svc.verifier = flip
            with self.assertRaises(KillSwitchEngaged):
                e.svc.apply(d["order_id"], tok)
            self.assertEqual((e.provider.calls, e.svc.store.get(d["order_id"]).state), ([], "draft"))

    def test_limits(self):
        e = Env()
        with self.assertRaises(LimitExceeded):
            e.buy(items=[dict(items()[0], unit_price="60.00")])             # > per order 100
        for _ in range(5):
            e.buy()                                                          # 133.00 today
        d = e.draft()
        with self.assertRaises(LimitExceeded) as c:
            e.svc.apply(d["order_id"], e.approve(d))
        self.assertIn("daily", str(c.exception))
        self.assertEqual(e.provider.charges, 5)
        e.clock.advance(86400)
        with self.assertRaises(DraftStateError):                                  # the old draft expired meanwhile
            e.svc.apply(d["order_id"], e.approve(d))
        self.assertEqual(e.buy()[1]["state"], "succeeded")                        # daily window reset

    def test_monthly_limit(self):
        e = Env(limits={"USD": {"per_order": "30", "daily": "30", "monthly": "60"}})
        e.buy(); e.clock.advance(86400); e.buy(); e.clock.advance(86400)
        d = e.draft()
        with self.assertRaises(LimitExceeded) as c:
            e.svc.apply(d["order_id"], e.approve(d))
        self.assertIn("monthly", str(c.exception))
        e.clock.advance(20 * 86400)
        self.assertEqual(e.buy()[1]["state"], "succeeded")                        # new month

    def test_currency_without_limits_cannot_be_drafted_or_spent(self):
        with self.assertRaises(MerchantNotAllowed):
            Env().draft(currency="EUR")

    def test_draft_expiry_and_merchant_removed(self):
        e = Env()
        d = e.draft()
        tok = e.approve(d)
        e.clock.advance(3601)
        with self.assertRaises(DraftStateError):
            e.svc.apply(d["order_id"], tok)
        e = Env()
        d = e.draft()
        e.cfg.merchants = frozenset()
        with self.assertRaises(MerchantNotAllowed):
            e.svc.apply(d["order_id"], e.approve(d))
        self.assertEqual(e.provider.calls, [])

    def test_discard(self):
        e = Env()
        d = e.draft()
        self.assertEqual(e.svc.discard(d["order_id"])["state"], "discarded")
        with self.assertRaises(DraftStateError):
            e.svc.apply(d["order_id"], e.approve(d))
        d2, _ = e.buy()
        with self.assertRaises(DraftStateError):
            e.svc.discard(d2["order_id"])


class UncertainOutcomeTests(unittest.TestCase):
    def attempt(self, e, d):
        return e.svc.apply(d["order_id"], e.approve(d))

    def test_every_uncertain_outcome_is_unknown_and_never_retried(self):
        for step in ["timeout", "error", "malformed", "unknown"]:
            e = Env(script=[step])
            d = e.draft()
            with self.assertRaises(OutcomeUnknown, msg=str(step)):
                self.attempt(e, d)
            self.assertEqual(e.svc.store.get(d["order_id"]).state, "unknown")
            for _ in range(3):
                with self.assertRaises(OutcomeUnknown):
                    self.attempt(e, d)
            self.assertEqual(len(e.provider.calls), 1, step)

    def test_success_without_provider_reference_is_unknown(self):
        e = Env()
        e.provider.charge = lambda req: PaymentResult("succeeded", None)
        d = e.draft()
        with self.assertRaises(OutcomeUnknown):
            self.attempt(e, d)

    def test_unknown_blocks_a_duplicate_draft_and_keeps_its_spend_reserved(self):
        e = Env(script=["timeout"])
        d = e.draft(idempotency_key="my-key-0002")
        with self.assertRaises(OutcomeUnknown):
            self.attempt(e, d)
        again = e.draft(idempotency_key="my-key-0002")
        self.assertEqual((again["order_id"], again["state"]), (d["order_id"], "unknown"))
        self.assertEqual(e.svc.store.spent("USD", 0), 2660)

    def test_decline_is_final_and_not_retried(self):
        for step in ("declined", "raise_declined"):
            e = Env(script=[step])
            d = e.draft()
            with self.assertRaises(PaymentFailed):
                self.attempt(e, d)
            self.assertEqual(e.svc.store.get(d["order_id"]).state, "failed")
            with self.assertRaises(DraftStateError):
                self.attempt(e, d)
            self.assertEqual((len(e.provider.calls), e.svc.store.spent("USD", 0)), (1, 0))

    def test_rate_limit_reports_retry_after_without_retrying_or_sleeping(self):
        e = Env(script=["rate_limited"])
        d = e.draft()
        with self.assertRaises(PaymentFailed) as c:
            self.attempt(e, d)
        self.assertEqual(c.exception.retry_after, 30)
        self.assertEqual(len(e.provider.calls), 1)

    def test_reconcile_to_succeeded_and_failed(self):
        e = Env(script=["timeout"])
        d = e.draft()
        with self.assertRaises(OutcomeUnknown):
            self.attempt(e, d)
        with self.assertRaises(NotFound):
            e.svc.get_receipt(d["order_id"])
        with self.assertRaises(ApprovalRequired):
            e.svc.reconcile(d["order_id"], "failed", e.approve(d, "apply"))
        with self.assertRaises(ValueError):
            e.svc.reconcile(d["order_id"], "succeeded", e.approve(d, "reconcile"))
        r = e.svc.reconcile(d["order_id"], "succeeded", e.approve(d, "reconcile"), "bank-ref-77")
        self.assertEqual((r["state"], r["receipt"]["provider_ref"]), ("succeeded", "bank-ref-77"))
        self.assertEqual(e.svc.get_receipt(d["order_id"])["total"], "26.60")
        with self.assertRaises(DraftStateError):
            e.svc.reconcile(d["order_id"], "failed", e.approve(d, "reconcile"))
        e2 = Env(script=["error"])
        d2 = e2.draft()
        with self.assertRaises(OutcomeUnknown):
            self.attempt(e2, d2)
        self.assertEqual(e2.svc.reconcile(d2["order_id"], "failed", e2.approve(d2, "reconcile"))["state"], "failed")
        self.assertEqual(e2.svc.store.spent("USD", 0), 0)

    def test_reconcile_only_for_unknown_orders(self):
        e = Env()
        d, _ = e.buy()
        with self.assertRaises(DraftStateError):
            e.svc.reconcile(d["order_id"], "failed", e.approve(d, "reconcile"))

    def test_concurrent_applies_charge_exactly_once(self):
        e = Env()
        d = e.draft()
        toks = [e.approve(d) for _ in range(8)]
        out = []

        def go(t):
            try:
                out.append(e.svc.apply(d["order_id"], t)["state"])
            except Exception as ex:
                out.append(type(ex).__name__)
        ts = [threading.Thread(target=go, args=(t,)) for t in toks]
        [t.start() for t in ts]
        [t.join() for t in ts]
        self.assertEqual(e.provider.charges, 1)
        self.assertEqual(len(e.provider.calls), 1)
        self.assertEqual(out.count("succeeded"), 8 - sum(1 for o in out if o != "succeeded"))

    def test_crash_mid_payment_becomes_unknown_after_restart(self):
        with tempfile.TemporaryDirectory() as dd:
            p = os.path.join(dd, "orders.db")
            e = Env(db=p)
            d = e.draft()
            e.provider.charge = lambda req: (_ for _ in ()).throw(KeyboardInterrupt())    # process dies mid-payment
            with self.assertRaises(KeyboardInterrupt):
                self.attempt(e, d)
            self.assertEqual(e.svc.store.get(d["order_id"]).state, "charging")
            e.svc.store.close()
            e2 = Env(db=p)
            self.assertEqual(e2.svc.store.get(d["order_id"]).state, "unknown")
            with self.assertRaises(OutcomeUnknown):
                e2.svc.apply(d["order_id"], e2.approve(d))
            self.assertEqual(e2.provider.calls, [])
            e2.svc.store.close()

    def test_mock_provider_dedupes_by_idempotency_key(self):
        from tara_checkout import PaymentRequest
        p = __import__("tara_checkout").MockPaymentProvider()
        r = PaymentRequest("o", "idem-key-1", "1.00", "USD", M, "default", "x")
        a, b = p.charge(r), p.charge(r)
        self.assertEqual((a.provider_ref, b.provider_ref, p.charges, len(p.calls)), (a.provider_ref, a.provider_ref, 1, 2))

    def test_open_draft_cap(self):
        e = Env(max_open_drafts=2)
        e.draft(); e.draft()
        with self.assertRaises(DraftStateError):
            e.draft()


if __name__ == "__main__":
    unittest.main()
