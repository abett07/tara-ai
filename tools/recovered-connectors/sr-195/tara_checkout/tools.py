"""Tool facade: arguments in, untrusted-wrapped dicts out. There is NO tool to release the kill switch, mint an approval
or read card data. apply/reconcile need an approval token that only a human-facing UI can mint."""
from .sanitize import wrap


class CheckoutTools:
    def __init__(self, service):
        self.svc = service

    def info(self):
        return wrap("checkout configuration", **self.svc.info())

    def create_order_draft(self, merchant, currency, items, tax="0", shipping="0", return_policy=None, source_url=None,
                           idempotency_key=None, payment_ref="default", total=None):
        r = self.svc.create_draft(merchant, currency, items, tax, shipping, return_policy, source_url, idempotency_key,
                                  payment_ref, total)
        return wrap(r["preview"]["merchant"], draft_id=r["order_id"], state=r["state"], preview=r["preview"],
                    payload_sha256=r["payload_sha256"], expires_in_seconds=r["expires_in_seconds"], caveats=r["caveats"],
                    next_step="Show this exact order to the user. Apply needs their approval; nothing was bought.")

    def preview_order(self, draft_id):
        r = self.svc.preview(draft_id)
        return wrap(r["preview"]["merchant"], draft_id=r["order_id"], state=r["state"], preview=r["preview"],
                    payload_sha256=r["payload_sha256"], expires_in_seconds=r["expires_in_seconds"], caveats=r["caveats"])

    def apply_order(self, draft_id, approval=None):
        return wrap("payment result", **self.svc.apply(draft_id, approval))

    def discard_draft(self, draft_id):
        return self.svc.discard(draft_id)

    def list_orders(self, limit=20, state=None):
        return wrap("local order log", **self.svc.list_orders(limit, state))

    def order_log(self, draft_id):
        return wrap("local order log", **self.svc.order_log(draft_id))

    def get_receipt(self, draft_id):
        return wrap(self.svc.get_receipt(draft_id)["merchant"], receipt=self.svc.get_receipt(draft_id))

    def reconcile_order(self, draft_id, outcome, approval=None, provider_ref=None):
        return wrap("reconciliation", **self.svc.reconcile(draft_id, outcome, approval, provider_ref))

    def kill_switch(self, reason="manual"):
        return self.svc.kill_switch(reason)
