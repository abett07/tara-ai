"""Reference approval gate. A human-facing UI calls grant() after showing the user the EXACT order (items, total, merchant)
and the action. The model never sees grant(); it can only pass a token back. A token is bound to one order id, the
order hash (which includes the total), the total itself and one action; it expires after ttl seconds (max 600), is
single-use, and a mismatching attempt does not consume it. Tokens are in memory only."""
import secrets
import time


class ApprovalGate:
    def __init__(self, clock=time.time, ttl=600, max_grants=200):
        self._clock, self.ttl, self.max_grants, self._grants = clock, max(1, min(int(ttl), 600)), max_grants, {}

    def grant(self, order_id, order_hash, total, action="apply"):
        now = self._clock()
        for k in [k for k, v in self._grants.items() if v[4] < now]:
            del self._grants[k]
        if len(self._grants) >= self.max_grants:
            raise RuntimeError("too many outstanding approvals")
        tok = "appr_" + secrets.token_urlsafe(16)
        self._grants[tok] = (order_id, order_hash, str(total), action, now + self.ttl)
        return tok

    def revoke_all(self):
        self._grants.clear()

    def __call__(self, order_id, approval, preview):
        entry = self._grants.get(approval) if isinstance(approval, str) else None
        if not entry:
            return False
        oid, h, total, action, exp = entry
        if self._clock() > exp:
            del self._grants[approval]
            return False
        preview = preview or {}
        if (oid != order_id or h != preview.get("order_hash") or total != str(preview.get("total"))
                or action != preview.get("action")):
            return False
        del self._grants[approval]
        return True
