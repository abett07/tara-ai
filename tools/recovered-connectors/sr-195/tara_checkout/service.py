"""CheckoutService: draft -> verify price -> approval -> atomic limit reserve -> ONE payment attempt -> receipt.
Unknown outcomes are never retried; the only way out of "unknown" is reconcile() with an approval."""
import logging
import secrets
import threading
import time

from .errors import (ApprovalRequired, CheckoutError, DraftStateError, FeatureDisabled, KillSwitchEngaged, MerchantNotAllowed,
                     NotCharged, NotFound, OutcomeUnknown, PaymentFailed, PriceMismatch, WritesDisabled)
from .killswitch import KillSwitch
from .models import build_order
from .payment import STATUSES, PaymentRequest, PaymentResult
from .redact import redact
from .store import OrderStore
from .verify import verify_order

log = logging.getLogger("tara_checkout")


def _iso(ts):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(ts))


class CheckoutService:
    def __init__(self, config, provider=None, verifier=None, approver=None, store=None, kill_switch=None, clock=time.time):
        """approver(order_id, approval, preview) must return the literal True (see ApprovalGate)."""
        self.cfg, self.provider, self.verifier, self.approver, self.clock = config, provider, verifier, approver, clock
        self.store = store or OrderStore(config.db_path, clock)
        self.kill = kill_switch or KillSwitch(config.kill_switch_path)
        self._apply_lock = threading.Lock()

    # --- guards -------------------------------------------------------------------------------------------
    def _need_enabled(self):
        if not self.cfg.enabled:
            raise FeatureDisabled("checkout is disabled (config.enabled must be True)")

    def _need_money(self):
        self._need_enabled()
        if self.kill.engaged:
            raise KillSwitchEngaged("kill switch is engaged; no order can be applied")
        if not self.cfg.writes_enabled:
            raise WritesDisabled("applying orders is disabled (config.writes_enabled must be True)")

    def _approved(self, order_id, approval, preview):
        if self.approver is None:
            raise ApprovalRequired("no approver is configured")
        try:
            ok = self.approver(order_id, approval, preview)
        except Exception:
            ok = False
        if ok is not True:
            raise ApprovalRequired("approval missing, expired, already used, or for a different order/total")

    # --- tools --------------------------------------------------------------------------------------------
    def info(self):
        self._need_enabled()
        c = self.cfg
        return {"merchants": sorted(c.merchants), "currencies": sorted(c.limits), "limits": {
                k: {a: str(b) for a, b in v.items()} for k, v in c.limits.items()},
                "writes_enabled": c.writes_enabled, "kill_switch_engaged": self.kill.engaged,
                "approval_ttl_seconds": c.approval_ttl, "price_tolerance": str(c.price_tolerance),
                "provider": getattr(self.provider, "name", None), "price_verifier_configured": self.verifier is not None,
                "storage": "local file" if c.db_path != ":memory:" else "memory only",
                "card_data": "never accepted, stored or logged"}

    def create_draft(self, merchant, currency, items, tax="0", shipping="0", return_policy=None, source_url=None,
                     idempotency_key=None, payment_ref="default", total=None):
        self._need_enabled()
        order = build_order(self.cfg, merchant, currency, items, tax, shipping, return_policy, source_url,
                            idempotency_key, payment_ref, total, new_key=lambda: "idem_" + secrets.token_hex(12))
        if currency not in self.cfg.limits:
            raise MerchantNotAllowed("no spend limits configured for %s" % currency)
        stored, created = self.store.insert_draft("ord_" + secrets.token_hex(8), order, self.cfg.max_open_drafts)
        if created:
            log.info("draft %s created (%s %s)", stored.order_id, order.total, order.currency)
        return self.preview(stored.order_id, stored=stored)

    def preview(self, order_id, stored=None):
        self._need_enabled()
        s = stored or self.store.get(order_id)
        caveats = ["tax and shipping are as drafted and are not re-verified", "no card data is held by this package"]
        if s.order.return_policy == "not stated":
            caveats.append("return policy was not stated")
        return {"order_id": s.order_id, "state": s.state, "preview": s.order.preview(), "payload_sha256": s.order_hash,
                "expires_in_seconds": max(0, int(s.created + self.cfg.draft_ttl - self.clock())) if s.state == "draft" else None,
                "caveats": caveats}

    def discard(self, order_id):
        self._need_enabled()
        with self.store.lock:
            s = self.store.get(order_id)
            if s.state != "draft":
                raise DraftStateError("only drafts can be discarded (order is %s)" % s.state)
            self.store.finish(order_id, "discarded", "discarded by user", expect=("draft",))
        return {"order_id": order_id, "state": "discarded"}

    def apply(self, order_id, approval):
        self._need_money()
        s = self.store.get(order_id)
        if s.state == "succeeded":
            return {"order_id": order_id, "state": "succeeded", "already_applied": True, "receipt": s.receipt}
        if s.state == "unknown":
            raise OutcomeUnknown("a previous attempt has an unknown outcome; check the merchant/bank, then reconcile. "
                                 "It is never retried automatically")
        if s.state != "draft":
            raise DraftStateError("order is %s, not a draft" % s.state)
        if self.clock() - s.created > self.cfg.draft_ttl:
            raise DraftStateError("draft expired; create a new draft")
        order = s.order
        if not self.cfg.host_allowed(order.merchant):
            raise MerchantNotAllowed("merchant is no longer in the allow-list")
        self.store.check_limits(order, self.cfg.limits)                # early, friendly; re-checked atomically below
        if self.provider is None:
            raise FeatureDisabled("no payment provider is configured")
        if self.verifier is None:
            raise PriceMismatch("no price verifier is configured; refusing to buy unverified prices")
        try:
            verify_order(order, self.verifier, self.cfg.price_tolerance)
        except PriceMismatch as e:
            self.store.note(order_id, "verify_failed", str(e))
            raise
        self._approved(order_id, approval, {"order_id": order_id, "order_hash": s.order_hash, "total": str(order.total),
                                            "currency": order.currency, "action": "apply"})
        with self._apply_lock:
            self._need_money()                                          # kill switch can flip while we verified/approved
            self.store.reserve(order_id, self.cfg.limits)              # atomic: limits + draft -> charging
            return self._charge(s, order)

    def _charge(self, s, order):
        req = PaymentRequest(s.order_id, order.idempotency_key, order.total, order.currency, order.merchant,
                             order.payment_ref, "T.A.R.A. order %s" % s.order_id)
        log.info("charging %s", s.order_id)
        try:
            res = self.provider.charge(req) if self.provider is not None else None     # exactly ONE attempt, no retry
        except NotCharged as e:
            self.store.finish(s.order_id, "failed", "not charged: %s" % e, event="not_charged")
            raise PaymentFailed("payment was not made: %s. Create a new draft to try again" % redact(str(e))[:100],
                                getattr(e, "retry_after", None)) from None
        except Exception as e:
            return self._unknown(s, "provider error %s" % type(e).__name__)
        if not isinstance(res, PaymentResult) or res.status not in STATUSES:
            return self._unknown(s, "provider returned a malformed result")
        if res.status == "declined":
            self.store.finish(s.order_id, "failed", "declined", event="declined")
            raise PaymentFailed("the payment was declined; nothing was charged")
        if res.status == "unknown" or not (isinstance(res.provider_ref, str) and res.provider_ref.strip()):
            return self._unknown(s, "provider reported an unconfirmed payment")
        receipt = self._receipt(s, order, redact(res.provider_ref)[:64])
        self.store.finish(s.order_id, "succeeded", "paid", provider_ref=receipt["provider_ref"], receipt=receipt)
        log.info("order %s succeeded", s.order_id)
        return {"order_id": s.order_id, "state": "succeeded", "receipt": receipt}

    def _unknown(self, s, why):
        self.store.finish(s.order_id, "unknown", why, event="unknown")
        log.warning("order %s outcome UNKNOWN (%s); never retried", s.order_id, why)
        raise OutcomeUnknown("the payment outcome is UNKNOWN (%s). Do NOT retry: check the merchant/bank, then reconcile" % why)

    def _receipt(self, s, order, provider_ref):
        now = int(self.clock())
        d = order.preview()
        return {"receipt_id": "rcpt_" + s.order_id[4:], "order_id": s.order_id, "paid_at": _iso(now), "merchant": order.merchant,
                "items": d["items"], "subtotal": d["subtotal"], "tax": d["tax"], "shipping": d["shipping"], "total": d["total"],
                "currency": order.currency, "return_policy": order.return_policy, "source_url": order.source_url,
                "idempotency_key": order.idempotency_key, "provider_ref": provider_ref,
                "payment_ref": order.payment_ref, "order_hash": s.order_hash,
                "note": "Totals are as drafted. Verify against the merchant's own confirmation."}

    def get_receipt(self, order_id):
        self._need_enabled()
        s = self.store.get(order_id)
        if s.state != "succeeded" or not s.receipt:
            raise NotFound("no receipt: order is %s" % s.state + (" (outcome unconfirmed)" if s.state == "unknown" else ""))
        return s.receipt

    def reconcile(self, order_id, outcome, approval, provider_ref=None):
        """Resolve an UNKNOWN order after a human checked the merchant/bank. Needs an approval for action "reconcile".
        Moves no money. outcome: "succeeded" (needs provider_ref or merchant confirmation id) | "failed"."""
        self._need_enabled()
        s = self.store.get(order_id)
        if s.state != "unknown":
            raise DraftStateError("only unknown orders can be reconciled (order is %s)" % s.state)
        if outcome not in ("succeeded", "failed") or (outcome == "succeeded" and not (isinstance(provider_ref, str) and provider_ref.strip())):
            raise ValueError("outcome must be succeeded (with provider_ref) or failed")
        self._approved(order_id, approval, {"order_id": order_id, "order_hash": s.order_hash, "total": str(s.order.total),
                                            "currency": s.currency, "action": "reconcile"})
        if outcome == "failed":
            self.store.finish(order_id, "failed", "reconciled: not charged", event="reconciled", expect=("unknown",))
            return {"order_id": order_id, "state": "failed"}
        receipt = self._receipt(s, s.order, redact(provider_ref)[:64])
        self.store.finish(order_id, "succeeded", "reconciled: charged", provider_ref=receipt["provider_ref"],
                          receipt=receipt, event="reconciled", expect=("unknown",))
        return {"order_id": order_id, "state": "succeeded", "receipt": receipt}

    def list_orders(self, limit=20, state=None):
        self._need_enabled()
        return {"orders": [o.summary() for o in self.store.list(limit, state)]}

    def order_log(self, order_id):
        self._need_enabled()
        self.store.get(order_id)
        return {"order_id": order_id, "events": self.store.events(order_id)}

    def kill_switch(self, reason="manual"):
        """Engage only. Releasing is a code-level action (KillSwitch.release(confirm=True)), never a tool."""
        self.kill.engage(reason)
        log.warning("kill switch engaged")
        return {"kill_switch_engaged": True}
