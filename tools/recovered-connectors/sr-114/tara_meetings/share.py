"""Sharing notes = local draft + approval-gated apply. Off by default (writes_enabled=False), allow-listed channels
and recipients, needs the meeting's own allow_sharing consent, shares NOTES only (never the raw transcript),
one attempt per draft (an uncertain outcome is never retried automatically)."""
import re

from .errors import (ApprovalRequired, Disabled, DraftStateError, ShareFailed, ShareNotAllowed)
from .export import render_markdown
from .redact import redact
from .text import sanitize

KIND = "meeting_share"
_RCPT = re.compile(r"^[a-z0-9._%+\-@#:]{1,100}$")


class ShareManager:
    def __init__(self, cfg, store, drafts, approver, sender, enter):
        self.cfg, self.store, self.drafts, self.approver, self.sender, self._enter = cfg, store, drafts, approver, sender, enter

    def _check_targets(self, channel, recipients):
        if not isinstance(channel, str) or channel not in self.cfg.share_channels:
            raise ShareNotAllowed("channel is not on the allow-list")
        if not isinstance(recipients, (list, tuple)) or not recipients or len(recipients) > self.cfg.max_recipients:
            raise ValueError("recipients must be a list of 1..%d entries" % self.cfg.max_recipients)
        allow = [a.lower() for a in self.cfg.share_recipients]
        out = []
        for r in recipients:
            r = r.strip().lower() if isinstance(r, str) else ""
            if not _RCPT.match(r):
                raise ValueError("bad recipient")
            if not any(r == a or (a.startswith("@") and r.endswith(a)) for a in allow):
                raise ShareNotAllowed("recipient is not on the allow-list")
            if r not in out:
                out.append(r)
        return out

    def _body(self, m, note):
        body = render_markdown(m, None, self.cfg.redact_pii_in_exports, self.cfg.max_share_chars)
        if note:
            body = "Note from sender: %s\n\n%s" % (sanitize(redact(note), 500), body)
        return body[:self.cfg.max_share_chars]

    def propose(self, meeting_id, channel, recipients, note=None):
        self._enter()
        m = self.store.get(meeting_id)
        if not m["consent"].get("allow_sharing"):
            raise ShareNotAllowed("this meeting's consent does not allow sharing")
        if not m["notes"]:
            raise ShareNotAllowed("no notes yet; summarise first")
        rcpts = self._check_targets(channel, recipients)
        d = self.drafts.create(KIND, {"meeting_id": meeting_id, "channel": channel, "recipients": rcpts,
                                      "subject": "Meeting notes: " + sanitize(redact(m["title"]), 120),
                                      "body": self._body(m, note)})
        out = d.preview("share")
        out["requires"] = "approval from the user's UI; nothing is sent until then"
        return out

    def show(self, draft_id):
        self._enter()
        return self.drafts.get(draft_id, KIND).preview("share")

    def discard(self, draft_id):
        self._enter()
        return {"discarded": self.drafts.discard(draft_id)}

    def apply(self, draft_id, approval):
        self._enter()
        if not self.cfg.writes_enabled:
            raise Disabled("writes are disabled (writes_enabled=False)")
        if self.sender is None:
            raise Disabled("no sender is configured")
        with self.drafts.lock:
            d = self.drafts.get(draft_id, KIND)
            if "share" in d.state:
                raise DraftStateError("share already attempted (state=%s); an uncertain outcome is not retried "
                                      "automatically - create a new draft" % d.state["share"])
            ok = self.approver(draft_id, approval, d.preview("share")) if self.approver else False
            if ok is not True:
                raise ApprovalRequired("approval missing, expired, reused or not for this exact draft")
            p = d.payload
            self.store.get(p["meeting_id"])               # still exists / not expired
            self._check_targets(p["channel"], p["recipients"])
            d.state["share"] = "sending"
            try:
                self.sender(p["channel"], list(p["recipients"]), p["subject"], p["body"])
            except Exception as e:
                d.state["share"] = "unknown"
                raise ShareFailed("send failed (%s); outcome unknown, not retried" % type(e).__name__)
            d.state["share"] = "done"
            return {"shared": True, "channel": p["channel"], "recipients": list(p["recipients"]),
                    "draft_id": draft_id}
