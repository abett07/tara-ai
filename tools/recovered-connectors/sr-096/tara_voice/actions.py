"""Voice-proposed actions. Hard rules:
 * a transcript can only PROPOSE an action; it becomes a local draft;
 * applying needs an approval token granted by a human UI (approver must return the literal True);
 * spoken/transcribed words never approve anything, and a token that shows up in voice input is rejected;
 * off by default, tool allow-list, size cap, single apply, outcome 'unknown' after an executor error.
"""
import json
import re

from .errors import (ActionNotAllowed, ApprovalRequired, Disabled, DraftStateError, VoiceError)
from .redact import redact
from .text import sanitize_transcript

KIND = "voice_action"
_TOOL = re.compile(r"^[a-z][a-z0-9_.\-]{0,63}$")


class ActionFailed(VoiceError):
    code = "action_failed"


class ActionManager:
    def __init__(self, cfg, store, approver=None, executor=None, recent_texts=lambda: ()):
        self.cfg, self.store, self.approver, self.executor = cfg, store, approver, executor
        self._recent = recent_texts

    def _check_enabled(self):
        if not self.cfg.actions_enabled:
            raise Disabled("voice actions are disabled")

    def propose(self, tool, args=None, heard=None):
        self._check_enabled()
        if not isinstance(tool, str) or not _TOOL.match(tool) or tool not in self.cfg.action_tools:
            raise ActionNotAllowed("tool is not on the action allow-list")
        args = {} if args is None else args
        if not isinstance(args, dict):
            raise ValueError("args must be an object")
        try:
            blob = json.dumps(args, sort_keys=True)
        except (TypeError, ValueError):
            raise ValueError("args must be JSON-serialisable")
        if len(blob.encode("utf-8")) > self.cfg.max_action_bytes:
            raise ValueError("args too large")
        heard_clean = None
        if heard is not None:
            heard_clean = sanitize_transcript(redact(heard), 300)[0]
        d = self.store.create(KIND, {"tool": tool, "args": args, "proposed_from": "voice",
                                     "heard_untrusted": heard_clean})
        out = d.preview("apply")
        out["requires"] = "approval from the user's UI; voice cannot approve"
        return out

    def show(self, draft_id):
        return self.store.get(draft_id, KIND).preview("apply")

    def discard(self, draft_id):
        return {"discarded": self.store.discard(draft_id)}

    def apply(self, draft_id, approval):
        self._check_enabled()
        if self.approver is None or self.executor is None:
            raise Disabled("no approver/executor configured")
        d = self.store.get(draft_id, KIND)
        if d.payload["tool"] not in self.cfg.action_tools:
            raise ActionNotAllowed("tool is not on the action allow-list")
        if not isinstance(approval, str) or not approval:
            raise ApprovalRequired("an approval token from the user's UI is required")
        if any(approval in t for t in self._recent() if isinstance(t, str)):
            raise ApprovalRequired("approval token appeared in voice input; rejected")
        with self.store.lock:
            if d.state.get("apply") in ("sending", "done", "unknown"):
                raise DraftStateError("this draft was already applied (state: %s)" % d.state["apply"])
            if self.approver(draft_id, approval, d.preview("apply")) is not True:
                raise ApprovalRequired("approval was not granted")
            d.state["apply"] = "sending"
        try:
            result = self.executor(d.payload["tool"], dict(d.payload["args"]))
        except Exception:
            d.state["apply"] = "unknown"
            raise ActionFailed("action failed; outcome unknown; do not retry blindly")
        d.state["apply"] = "done"
        return {"draft_id": draft_id, "state": "done", "result": result}
