"""Local draft store + approval gate. Nothing here touches the network.
A draft's hash covers its WHOLE payload, including price, cancellation policy and idempotency key."""
import re
import secrets
import threading
import time

from .errors import DraftNotFound, DraftStateError
from .model import sha

_ID_RE = re.compile(r"^drf_[0-9a-f]{12}$")
# open -> applying -> done | failed (re-appliable with a NEW approval) | unknown | price_changed (dead)
FINAL = ("done", "unknown", "price_changed", "applying")


class Draft:
    def __init__(self, draft_id, kind, payload, created, warnings=()):
        self.id, self.kind, self.payload, self.created = draft_id, kind, payload, created
        self.warnings = list(warnings)
        self.state = "open"
        self.result = None
        self.sha256 = sha(payload)

    def preview(self, action="apply"):
        return {"draft_id": self.id, "kind": self.kind, "action": action, "state": self.state,
                "payload": self.payload, "payload_sha256": self.sha256, "warnings": list(self.warnings)}


class DraftStore:
    def __init__(self, clock=time.time, ttl=3600, max_drafts=50):
        self._clock, self.ttl, self.max_drafts = clock, ttl, max_drafts
        self._d, self.lock = {}, threading.RLock()

    def create(self, kind, payload, warnings=()):
        with self.lock:
            if len(self._d) >= self.max_drafts:
                for k in [k for k, v in self._d.items() if v.state in ("done", "price_changed")][:10]:
                    del self._d[k]
                if len(self._d) >= self.max_drafts:
                    raise DraftStateError("too many open drafts; finish or discard some first")
            d = Draft("drf_" + secrets.token_hex(6), kind, payload, self._clock(), warnings)
            self._d[d.id] = d
            return d

    def get(self, draft_id):
        d = self._d.get(draft_id) if isinstance(draft_id, str) and _ID_RE.match(draft_id) else None
        if d is None:
            raise DraftNotFound("no such draft")
        if self._clock() - d.created > self.ttl and d.state not in ("applying", "unknown"):
            raise DraftStateError("draft expired; create a new draft")
        return d

    def discard(self, draft_id):
        with self.lock:
            d = self._d.get(draft_id)
            if d is None or d.state in ("applying", "unknown"):
                return False
            del self._d[draft_id]
            return True


class ApprovalGate:
    """Reference approver. A human-facing UI calls grant() AFTER showing the user the exact draft (item,
    time, price, cancellation policy, total); the model never sees grant(). A token is bound to one draft id
    and its content hash (so any price change makes it useless), expires after ttl (600 s), is single use and
    is NOT consumed by a mismatching attempt."""

    def __init__(self, clock=time.time, ttl=600):
        self._clock, self.ttl, self._grants = clock, ttl, {}

    def grant(self, draft_id, payload_sha256):
        if not payload_sha256:
            raise ValueError("payload_sha256 is required")
        tok = "appr_" + secrets.token_urlsafe(16)
        self._grants[tok] = (draft_id, payload_sha256, self._clock() + self.ttl)
        return tok

    def __call__(self, draft_id, approval, preview):
        entry = self._grants.get(approval) if isinstance(approval, str) else None
        if not entry:
            return False
        did, sha_, exp = entry
        if self._clock() > exp:
            del self._grants[approval]
            return False
        preview = preview or {}
        if did != draft_id or sha_ != preview.get("payload_sha256") or preview.get("action") != "apply":
            return False
        del self._grants[approval]
        return True
