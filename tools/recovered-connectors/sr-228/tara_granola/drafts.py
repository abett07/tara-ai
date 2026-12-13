"""Local draft store + approval gate (same pattern as the sibling T.A.R.A. packages). No network."""
import hashlib
import json
import re
import secrets
import threading
import time

from .errors import DraftNotFound, DraftStateError

_ID_RE = re.compile(r"^drf_[0-9a-f]{12}$")


class Draft:
    def __init__(self, draft_id, kind, payload, created):
        self.id, self.kind, self.payload, self.created = draft_id, kind, payload, created
        self.state = {}   # action -> sending | done | unknown (never auto-retried)
        self.sha256 = hashlib.sha256(json.dumps(payload, sort_keys=True).encode()).hexdigest()

    def preview(self, action=None):
        return {"draft_id": self.id, "kind": self.kind, "action": action, "state": dict(self.state),
                "payload": self.payload, "payload_sha256": self.sha256}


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

    def get(self, draft_id, kind):
        d = self._d.get(draft_id) if isinstance(draft_id, str) and _ID_RE.match(draft_id) else None
        if d is None or d.kind != kind:
            raise DraftNotFound("no such draft")
        if self._clock() - d.created > self.ttl:
            raise DraftStateError("draft expired; create a new draft")
        return d

    def discard(self, draft_id):
        with self.lock:
            return self._d.pop(draft_id, None) is not None


class ApprovalGate:
    """Reference approver. Only a human-facing UI may call grant(), after showing the exact draft. Tokens are bound
    to one draft id, its content hash and one action, expire after ttl (max 600 s), are single use and are not
    consumed by a mismatching attempt. Nothing model-facing can call grant()."""

    def __init__(self, clock=time.time, ttl=600):
        self._clock, self.ttl, self._grants = clock, min(int(ttl), 600), {}

    def grant(self, draft_id, payload_sha256, action):
        if not (isinstance(draft_id, str) and isinstance(payload_sha256, str) and payload_sha256
                and isinstance(action, str) and action):
            raise ValueError("a grant must be bound to a draft id, its content hash and an action")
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
