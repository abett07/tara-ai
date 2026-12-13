"""Hand-off of action items to other T.A.R.A. modules: a local DRAFT object only. Nothing is sent unless the user's
approver returns the literal True for this exact draft and writes_enabled is on. The package bundles no sender: the
caller injects sender(target, handoff_dict)."""
import copy

from .actions import extract_action_items
from .errors import (ApprovalRequired, ConsentRequired, Disabled, DraftStateError, HandoffFailed, HandoffNotAllowed,
                     NotFound)
from .redact import redact, redact_pii
from .text import wrap_untrusted

ACTION = "handoff"


class HandoffManager:
    def __init__(self, cfg, store, drafts, approver, sender, enter):
        self.cfg, self.store, self.drafts, self.approver, self.sender, self._enter = cfg, store, drafts, approver, sender, enter

    def propose(self, meeting_id, target, items=None, redact_pii_flag=True):
        self._enter()
        rec = self.store.get(meeting_id)
        if rec["consent"].get("allow_handoff") is not True:
            raise ConsentRequired("this meeting was imported without consent allow_handoff=True")
        if target not in self.cfg.handoff_targets:
            raise HandoffNotAllowed("target is not in the handoff_targets allow-list")
        found = extract_action_items(rec["meeting"], self.cfg.max_action_items)
        if items is None:
            idx = list(range(len(found)))
        else:
            if not isinstance(items, list) or not all(isinstance(i, int) and not isinstance(i, bool) and 0 <= i < len(found)
                                                      for i in items):
                raise ValueError("items must be a list of valid action item indexes")
            idx = sorted(set(items))
        if not idx:
            raise NotFound("no action items to hand off")
        f = redact_pii if redact_pii_flag else (lambda s: s)
        payload = {"kind": "granola_action_items", "target": target, "meeting_id": meeting_id,
                   "meeting_title": f(redact(rec["meeting"]["title"])), "pii_redacted": bool(redact_pii_flag),
                   "items": [{"text": f(redact(found[i]["text"])), "owner": f(redact(found[i]["owner"])),
                              "due": found[i]["due"], "source": found[i]["source"]} for i in idx],
                   "origin": "granola", "untrusted_content": True}
        d = self.drafts.create("handoff", payload)
        return wrap_untrusted(d.preview(ACTION), note="Draft only. Nothing was sent.")

    def show(self, draft_id):
        self._enter()
        return wrap_untrusted(self.drafts.get(draft_id, "handoff").preview(ACTION))

    def discard(self, draft_id):
        self._enter()
        return {"discarded": self.drafts.discard(draft_id)}

    def apply(self, draft_id, approval):
        self._enter()
        if not self.cfg.writes_enabled:
            raise Disabled("writes are disabled (writes_enabled=False)")
        if self.sender is None:
            raise HandoffNotAllowed("no hand-off sender is configured")
        d = self.drafts.get(draft_id, "handoff")
        if d.payload["target"] not in self.cfg.handoff_targets:
            raise HandoffNotAllowed("target is not in the handoff_targets allow-list")
        if d.state.get(ACTION):
            raise DraftStateError("this draft was already attempted (state: %s); it is never retried" % d.state[ACTION])
        self.store.get(d.payload["meeting_id"])          # the meeting must still be inside its retention period
        try:
            ok = self.approver(draft_id, approval, d.preview(ACTION)) is True
        except Exception:
            ok = False
        if not ok:
            raise ApprovalRequired("approval missing, expired, used or not for this exact draft")
        d.state[ACTION] = "sending"
        try:
            res = self.sender(d.payload["target"], copy.deepcopy(d.payload))
        except Exception:
            d.state[ACTION] = "unknown"
            raise HandoffFailed("hand-off failed; the outcome is unknown and it will not be retried automatically")
        if res is False:
            d.state[ACTION] = "unknown"
            raise HandoffFailed("hand-off was refused by the receiver; it will not be retried automatically")
        d.state[ACTION] = "done"
        return {"draft_id": draft_id, "state": "done", "target": d.payload["target"], "items": len(d.payload["items"])}
