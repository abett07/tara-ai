"""Local draft store + approval gate. Nothing here touches the network."""
import copy
import hashlib
import json
import re
import secrets
import threading
import time

from .errors import DraftNotFound, DraftStateError

_ID_RE = re.compile(r"^drf_[0-9a-f]{12}$")


def payload_hash(payload):
    return hashlib.sha256(json.dumps(payload, sort_keys=True).encode("utf-8")).hexdigest()


class Draft:
    """kind says what the draft is (and therefore which single action may apply it). The payload is deep-copied in
    and out, hashed once at creation, and re-hashed before apply (a changed payload is refused)."""

    def __init__(self, draft_id, kind, payload, created, action):
        self.id, self.kind, self.created, self.action = draft_id, kind, created, action
        self._payload = copy.deepcopy(payload)
        self.state = {}   # action -> sending | done | failed (retry needs a NEW approval) | unknown (never auto-retried)
        self.sha256 = payload_hash(self._payload)

    @property
    def payload(self):
        return copy.deepcopy(self._payload)

    def intact(self):
        return payload_hash(self._payload) == self.sha256

    def preview(self, action=None):
        return {"draft_id": self.id, "kind": self.kind, "action": action or self.action, "state": dict(self.state),
                "payload": self.payload, "payload_sha256": self.sha256}


class DraftStore:
    def __init__(self, clock=time.time, ttl=3600, max_drafts=100):
        self._clock, self.ttl, self.max_drafts = clock, ttl, max_drafts
        self._d, self.lock = {}, threading.RLock()

    def create(self, kind, payload, action):
        with self.lock:
            if len(self._d) >= self.max_drafts:
                for k in [k for k, v in self._d.items() if "done" in v.state.values()][:10]:
                    del self._d[k]
                if len(self._d) >= self.max_drafts:
                    raise DraftStateError("too many open drafts; finish or discard some first")
            d = Draft("drf_" + secrets.token_hex(6), kind, payload, self._clock(), action)
            self._d[d.id] = d
            return d

    def get(self, draft_id, kinds=None):
        kinds = None if kinds is None else ((kinds,) if isinstance(kinds, str) else tuple(kinds))
        d = self._d.get(draft_id) if isinstance(draft_id, str) and _ID_RE.match(draft_id) else None
        if d is None or (kinds is not None and d.kind not in kinds):
            raise DraftNotFound("no such draft")
        if self._clock() - d.created > self.ttl:
            raise DraftStateError("draft expired; create a new draft")
        return d

    def discard(self, draft_id):
        with self.lock:
            return self._d.pop(draft_id, None) is not None

    def list(self):
        return [{"draft_id": d.id, "kind": d.kind, "action": d.action, "state": dict(d.state)} for d in self._d.values()]


class ApprovalGate:
    """Reference approver. A human-facing UI calls grant() after showing the user the exact draft and action.
    The model never sees grant(); it can only pass a token back. Tokens are bound to one draft id, its content
    hash and one action, expire after ttl seconds (default 600), are single-use, and are not consumed by a
    mismatching attempt. Returns the literal True only for a valid token."""

    def __init__(self, clock=time.time, ttl=600):
        self._clock, self.ttl, self._grants = clock, ttl, {}

    def grant(self, draft_id, payload_sha256, action):
        if not payload_sha256 or not action:
            raise ValueError("a grant must be bound to the draft hash and the action")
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
