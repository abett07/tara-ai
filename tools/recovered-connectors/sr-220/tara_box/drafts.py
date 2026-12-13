"""Local draft store + approval gate. Nothing here touches Box."""
import hashlib
import json
import re
import secrets
import threading
import time

from .errors import DraftNotFound, DraftStateError

_ID_RE = re.compile(r"^drf_[0-9a-f]{12}\Z")


class Draft:
    def __init__(self, draft_id, kind, payload, created):
        self.id, self.kind, self.payload, self.created = draft_id, kind, payload, created
        self.state = {}   # "apply" -> sending | done | failed (needs a NEW approval) | unknown (never auto-retried)
        self.sha256 = self.digest()

    def digest(self):
        return hashlib.sha256(json.dumps(self.payload, sort_keys=True).encode()).hexdigest()

    def preview(self, action=None):
        """Shown to the human approver. payload_sha256 is recomputed, so a mutated payload cannot reuse a token."""
        return {"draft_id": self.id, "kind": self.kind, "action": action, "state": dict(self.state),
                "payload": self.payload, "payload_sha256": self.digest()}


class DraftStore:
    def __init__(self, clock=time.time, ttl=3600, max_drafts=50):
        self._clock, self.ttl, self.max_drafts = clock, ttl, max_drafts
        self._d, self.lock = {}, threading.RLock()

    def create(self, kind, payload):
        with self.lock:
            if len(self._d) >= self.max_drafts:
                for k in [k for k, v in self._d.items() if "done" in v.state.values()][:10]:
                    del self._d[k]
                if len(self._d) >= self.max_drafts:
                    raise DraftStateError("too many open drafts; finish or discard some first")
            d = Draft("drf_" + secrets.token_hex(6), kind, payload, self._clock())
            self._d[d.id] = d
            return d

    def get(self, draft_id):
        d = self._d.get(draft_id) if isinstance(draft_id, str) and _ID_RE.match(draft_id) else None
        if d is None:
            raise DraftNotFound("no such draft")
        if self._clock() - d.created > self.ttl:
            raise DraftStateError("draft expired; create a new draft")
        return d

    def discard(self, draft_id):
        with self.lock:
            return self._d.pop(draft_id, None) is not None


class ApprovalGate:
    """Reference approver. A human-facing UI calls grant() after showing the user the exact draft; the model never
    sees grant(). Tokens are bound to one draft id AND its content hash (and optionally one action), expire after
    ttl seconds (600), are single use, and a mismatching attempt does not consume them."""

    def __init__(self, clock=time.time, ttl=600):
        self._clock, self.ttl, self._grants = clock, min(ttl, 600), {}

    def grant(self, draft_id, payload_sha256, action="apply"):
        if not payload_sha256:
            raise ValueError("a token must be bound to the draft's content hash")
        tok = "appr_" + secrets.token_urlsafe(16)
        self._grants[tok] = (draft_id, payload_sha256, action, self._clock() + self.ttl)
        return tok

    def __call__(self, draft_id, approval, preview):
        entry = self._grants.get(approval) if isinstance(approval, str) else None
        if not entry:
            return False
        did, sha, action, exp = entry
        if self._clock() > exp:
            del self._grants[approval]
            return False
        preview = preview or {}
        if did != draft_id or sha != preview.get("payload_sha256") or action != preview.get("action"):
            return False
        del self._grants[approval]
        return True
