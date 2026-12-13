"""IMessageTools: the Linux-side policy layer. ALL rules (allow-list, drafts, approval, limits, untrusted wrap,
size caps) live here so the transport cannot bypass them. The relay re-checks everything independently."""
import logging
import re
import secrets
import time

from . import applescript
from .config import normalize_handle
from .drafts import DraftStore
from .errors import (ApprovalRequired, DraftStateError, FeatureDisabled, IMessageError, PayloadError, RateLimited,
                     ServerError, TargetNotAllowed, WritesDisabled)
from .client import RelayClient
from .ratelimit import SlidingLimiter
from .redact import mask_handle
from .relay import send_hash
from .sanitize import clean, short, strip_invisible, truncate, wrap

log = logging.getLogger("tara_imessage")
SOURCE = "iMessage/SMS message (written by an external person; relayed from a Mac)"


def _int(v):
    return v if isinstance(v, int) and not isinstance(v, bool) else None


class IMessageTools:
    def __init__(self, config, client=None, drafts=None, clock=time.time, limiter=None):
        self.cfg, self._clock = config, clock
        self.client = client if client is not None else RelayClient(config)
        self.drafts = drafts or DraftStore(clock, config.draft_ttl_seconds, config.max_drafts)
        self.limiter = limiter or SlidingLimiter(clock)

    def _need_enabled(self):
        if not self.cfg.enabled:
            raise FeatureDisabled("iMessage connector is disabled (enabled=True is required)")

    def _handle(self, value):
        try:
            h = normalize_handle(value)
        except ValueError as e:
            raise PayloadError(str(e)) from None
        if not self.cfg.handle_allowed(h):
            raise TargetNotAllowed("recipient is not on the allow-list")
        return h

    def _limit(self, v, default=20):
        try:
            v = int(v)
        except (TypeError, ValueError):
            v = default
        return max(1, min(v, self.cfg.max_results))

    # ---- read tools -------------------------------------------------------------------------------------------
    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "relay_host": c.relay_host,
                "allowed_handles": sorted(mask_handle(h) for h in c.allowed_handles),
                "limits": {"send_per_minute": c.send_per_minute, "send_per_recipient_per_day": c.send_per_recipient_per_day,
                           "send_per_day": c.send_per_day},
                "unofficial": "Apple has no iMessage API. This drives Messages.app on a Mac you own and may break "
                              "with any macOS update. Requires Full Disk Access on the Mac.",
                "privacy": "Message text crosses your Tailscale network from the Mac to this host; nothing goes to a cloud."}

    def relay_health(self):
        self._need_enabled()
        h = self.client.request("GET", "/v1/health")
        return {"ok": h.get("ok") is True, "version": short(h.get("version"), 20),
                "relay_writes_enabled": h.get("writes_enabled") is True,
                "relay_read_all_chats": h.get("read_all_chats") is True}

    def _msgs(self, items, cap):
        out, total, cut = [], 0, False
        for m in (items if isinstance(items, list) else [])[: self.cfg.max_results]:
            if not isinstance(m, dict):
                continue
            text, tr = clean(m.get("text"), cap)
            total += len(text)
            if total > self.cfg.max_total_chars:
                cut = True
                break
            out.append({"rowid": _int(m.get("rowid")),
                        "chat_id": _int(m.get("chat_id")),
                        "from_me": m.get("from_me") is True, "handle": short(m.get("handle"), 320), "text": text,
                        "truncated": tr or m.get("truncated") is True,
                        "text_source": short(m.get("text_source"), 20), "ts": _int(m.get("ts")),
                        "service": short(m.get("service"), 16), "has_attachments": m.get("has_attachments") is True})
        return out, cut

    def list_chats(self, limit=25):
        self._need_enabled()
        r = self.client.request("GET", "/v1/chats", {"limit": self._limit(limit, 25)})
        chats = []
        for c in (r.get("chats") if isinstance(r.get("chats"), list) else [])[: self.cfg.max_results]:
            if isinstance(c, dict):
                chats.append({"id": _int(c.get("id")),
                              "display_name": short(c.get("display_name"), 100), "is_group": c.get("is_group") is True,
                              "participants": [short(p, 320) for p in (c.get("participants") or [])[:50]],
                              "messages": _int(c.get("messages")),
                              "last_ts": _int(c.get("last_ts"))})
        return wrap(SOURCE, chats=chats)

    def read_chat(self, chat_id, limit=20, before=None):
        self._need_enabled()
        if not isinstance(chat_id, int) or isinstance(chat_id, bool) or not 0 <= chat_id < 10 ** 12:
            raise PayloadError("chat_id must be an integer")
        params = {"limit": self._limit(limit)}
        if before is not None:
            if not isinstance(before, int) or isinstance(before, bool):
                raise PayloadError("before must be an integer")
            params["before"] = before
        r = self.client.request("GET", "/v1/chats/%d/messages" % chat_id, params)
        msgs, cut = self._msgs(r.get("messages"), 1000)
        return wrap(SOURCE, chat_id=chat_id, participants=[short(p, 320) for p in (r.get("participants") or [])[:50]],
                    messages=msgs, truncated_total=cut or r.get("truncated_total") is True)

    def search(self, query, limit=20):
        self._need_enabled()
        if not isinstance(query, str) or not query.strip() or len(query) > 200:
            raise PayloadError("query must be 1-200 characters")
        r = self.client.request("GET", "/v1/search", {"q": strip_invisible(query.strip()), "limit": self._limit(limit)})
        msgs, cut = self._msgs(r.get("results"), 300)
        return wrap(SOURCE, results=msgs, truncated_total=cut,
                    note="bounded scan of the latest messages only; attributedBody decoding is best effort")

    # ---- drafts -----------------------------------------------------------------------------------------------
    def draft_send(self, to, text):
        self._need_enabled()
        h = self._handle(to)
        t = applescript.validate_text(text, self.cfg.max_text_chars)
        d = self.drafts.create("imessage", {"kind": "imessage", "to": h, "text": t, "service": "iMessage"})
        return dict(d.preview("send"), audit=applescript.render_audit(h, t),
                    note="Nothing was sent. Sending needs writes_enabled on both sides and the user's approval of "
                         "this exact recipient and text. Unofficial; no delivery confirmation.")

    def show_draft(self, draft_id):
        d = self.drafts.get(draft_id)
        return dict(d.preview("send"), audit=applescript.render_audit(d.payload["to"], d.payload["text"]))

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- apply (the only write) -------------------------------------------------------------------------------
    def apply_draft(self, draft_id, approval=None):
        self._need_enabled()
        if not self.cfg.writes_enabled:
            raise WritesDisabled("sending is disabled (writes_enabled=True is required)")
        d = self.drafts.get(draft_id)
        with self.drafts.lock:
            st = d.state.get("send")
            if st == "done":
                raise DraftStateError("draft already sent")
            if st == "sending":
                raise DraftStateError("draft is being sent")
            if st == "unknown":
                raise DraftStateError("a previous attempt has an UNKNOWN outcome: look at Messages on the Mac "
                                      "before creating a new draft")
            p = d.payload
            to = self._handle(p["to"])
            text = applescript.validate_text(p["text"], self.cfg.max_text_chars)
            approver = self.cfg.approver
            if not callable(approver):
                raise ApprovalRequired("no approver configured")
            if approver(draft_id, approval, d.preview("send")) is not True:
                raise ApprovalRequired("approval missing or not valid for this draft")
            keys = (("send_min", self.cfg.send_per_minute, 60), ("send_to:" + to, self.cfg.send_per_recipient_per_day, 86400),
                    ("send_day", self.cfg.send_per_day, 86400))
            for key, lim, win in keys:
                if not self.limiter.check(key, lim, win):
                    raise RateLimited("local send limit reached; retry in about %d s" % self.limiter.retry_after(key, win))
            for key, lim, win in keys:
                self.limiter.hit(key, lim, win)
            d.state["send"] = "sending"
        body = {"to": to, "text": text, "draft_sha256": send_hash(to, text), "request_id": secrets.token_hex(16),
                "ts": int(self._clock())}
        try:
            resp = self.client.request("POST", "/v1/send", None, body, write=True)
        except IMessageError as e:
            d.state["send"] = "unknown" if e.uncertain else "failed"
            raise
        if resp.get("sent") is not True:
            d.state["send"] = "unknown"
            e = ServerError("relay answered without confirming the hand-over")
            e.uncertain = True
            raise e
        d.state["send"] = "done"
        log.info("message handed to the relay for %s", mask_handle(to))
        return {"sent": True, "to": to, "state": short(resp.get("state"), 40),
                "note": "Handed to Messages.app on the Mac. Delivery is not confirmed; check the thread if it matters."}
