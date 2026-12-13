"""WhatsAppTools: the policy layer. ALL rules (allow-lists, window, opt-out, limits, approval, untrusted wrap,
size caps) live here so transports and storage cannot bypass them."""
import hashlib
import logging
import os
import re
import secrets
import time

from .config import normalize_number
from .drafts import DraftStore
from .errors import (ApprovalRequired, BadRequest, DraftStateError, FeatureDisabled, MediaDisabled, NotFound,
                     OptedOut, PayloadError, RateLimited, ServerError, TargetNotAllowed, Unsupported, WhatsAppError,
                     WindowClosed, WritesDisabled)
from .graph import GraphHTTP
from .ratelimit import SlidingLimiter
from .redact import mask_number
from .sanitize import clean, short, strip_invisible, truncate, wrap

log = logging.getLogger("tara_whatsapp")

_WAMID = re.compile(r"^[A-Za-z0-9_=.\-]{5,200}$")
_LANG = re.compile(r"^[a-z]{2,3}(_[A-Z]{2})?$")
_CURSOR = re.compile(r"^[A-Za-z0-9_\-=+/]{1,200}$")
_EXT = {"image/jpeg": ".jpg", "image/png": ".png", "audio/ogg": ".ogg", "application/pdf": ".pdf"}
SOURCE = "WhatsApp message (sent by an external person via Meta)"


def _iso(ts):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(ts)) if ts else None


class WhatsAppTools:
    def __init__(self, config, store, graph=None, drafts=None, clock=time.time, limiter=None):
        self.cfg, self.store, self._clock = config, store, clock
        self.graph = graph if graph is not None else GraphHTTP(config)
        self.drafts = drafts or DraftStore(clock, config.draft_ttl_seconds, config.max_drafts)
        self.limiter = limiter or SlidingLimiter(clock)

    # ---- guards ---------------------------------------------------------------------------------------------
    def _need_enabled(self):
        if not self.cfg.enabled:
            raise FeatureDisabled("WhatsApp connector is disabled (enabled=True is required)")

    def _number(self, number):
        try:
            n = normalize_number(number)
        except ValueError as e:
            raise PayloadError(str(e)) from None
        if not self.cfg.number_allowed(n):
            raise TargetNotAllowed("number is not on the allow-list")
        return n

    def _limit(self, v, default=20):
        try:
            v = int(v)
        except (TypeError, ValueError):
            v = default
        return max(1, min(v, self.cfg.max_results))

    def _window(self, n):
        last = self.store.last_inbound(n)
        now = int(self._clock())
        left = max(0, last + self.cfg.window_seconds - now) if last else 0
        return {"open": left > 0, "last_inbound": last or None, "last_inbound_iso": _iso(last),
                "seconds_left": left, "expires_iso": _iso(last + self.cfg.window_seconds) if last else None}

    # ---- read tools -----------------------------------------------------------------------------------------
    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "media_download_enabled":
                c.media_download_enabled, "api_version": c.api_version,
                "phone_number_id_set": bool(c.phone_number_id), "waba_id_set": bool(c.waba_id),
                "allowed_numbers": sorted(mask_number(n) for n in c.allowed_numbers),
                "allowed_templates": sorted(c.allowed_templates), "window_hours": c.window_seconds / 3600.0,
                "limits": {"send_per_minute": c.send_per_minute,
                           "send_per_recipient_per_day": c.send_per_recipient_per_day,
                           "send_per_day": c.send_per_day, "webhook_per_minute": c.webhook_per_minute},
                "privacy": "Messages pass through Meta's cloud; stored locally in clear text (SQLite).",
                "notice": "Business verification and per-conversation pricing may apply (unverified)."}

    def list_conversations(self, limit=25):
        self._need_enabled()
        rows = self.store.conversations(self.cfg.allowed_numbers, self._limit(limit, 25))
        out = []
        for r in rows:
            w = self._window(r["wa_id"])
            out.append({"number": r["wa_id"], "profile_name": short(r["profile_name"], 100), "messages": r["messages"],
                        "last_activity_iso": _iso(r["last_ts"]), "window_open": w["open"],
                        "opted_out": bool(r["opted_out"])})
        return wrap(SOURCE, conversations=out)

    def read_conversation(self, number, limit=20, before_ts=None):
        self._need_enabled()
        n = self._number(number)
        if before_ts is not None and (not isinstance(before_ts, int) or isinstance(before_ts, bool)):
            raise PayloadError("before_ts must be an integer")
        rows = self.store.messages(n, self._limit(limit), before_ts)
        msgs, total, cut = [], 0, False
        for r in rows:
            text, tr = truncate(r["text"], 1000)
            total += len(text)
            if total > self.cfg.max_total_chars:
                cut = True
                break
            msgs.append({"wamid": r["wamid"], "direction": r["direction"], "type": r["mtype"], "text": text,
                         "truncated": tr, "ts": r["ts"], "iso": _iso(r["ts"]), "status": r["status"] or None,
                         "has_media": bool(r["media_id"])})
        c = self.store.contact(n) or {}
        return wrap(SOURCE, number=n, profile_name=short(c.get("profile_name"), 100), messages=msgs,
                    truncated_total=cut, window=self._window(n), opted_out=bool(c.get("opted_out")))

    def search_messages(self, query, limit=20):
        self._need_enabled()
        if not isinstance(query, str) or not query.strip() or len(query) > 200:
            raise PayloadError("query must be 1-200 characters")
        rows = self.store.search(self.cfg.allowed_numbers, strip_invisible(query.strip()), self._limit(limit))
        res = [{"number": r["wa_id"], "wamid": r["wamid"], "direction": r["direction"], "iso": _iso(r["ts"]),
                "text": truncate(r["text"], 300)[0]} for r in rows]
        return wrap(SOURCE, results=res)

    def window_status(self, number):
        self._need_enabled()
        n = self._number(number)
        w = self._window(n)
        out = self.store.is_opted_out(n)
        return dict(w, number=n, opted_out=out, template_required=not w["open"],
                    can_draft_text=w["open"] and not out)

    def list_optouts(self):
        self._need_enabled()
        return {"optouts": [{"number": r["wa_id"], "since_iso": _iso(r["opted_out_at"])}
                            for r in self.store.optouts()]}

    def list_templates(self, limit=25, after=None):
        self._need_enabled()
        if not self.cfg.waba_id:
            raise Unsupported("waba_id is not configured")
        params = {"fields": "name,language,status,category", "limit": self._limit(limit, 25)}
        if after is not None:
            if not isinstance(after, str) or not _CURSOR.match(after):
                raise PayloadError("invalid cursor")
            params["after"] = after
        resp = self.graph.request("GET", "/%s/%s/message_templates" % (self.cfg.api_version, self.cfg.waba_id), params)
        items = []
        for t in (resp.get("data") if isinstance(resp.get("data"), list) else [])[:100]:
            if isinstance(t, dict):
                items.append({"name": short(t.get("name"), 512), "language": short(t.get("language"), 16),
                              "status": short(t.get("status"), 32), "category": short(t.get("category"), 32),
                              "draftable": t.get("name") in self.cfg.allowed_templates
                              and t.get("status") == "APPROVED"})
        nxt = None
        cur = ((resp.get("paging") or {}).get("cursors") or {}).get("after") if isinstance(resp.get("paging"), dict) else None
        if isinstance(cur, str) and _CURSOR.match(cur):
            nxt = cur
        return wrap("WhatsApp template list (Meta)", templates=items, next_cursor=nxt)

    # ---- drafts ---------------------------------------------------------------------------------------------
    def _check_recipient(self, n):
        if self.store.is_opted_out(n):
            raise OptedOut("this number opted out; do not message it")

    def draft_text(self, number, body):
        self._need_enabled()
        n = self._number(number)
        self._check_recipient(n)
        if not isinstance(body, str):
            raise PayloadError("body must be a string")
        text = strip_invisible(body).strip()
        if not text:
            raise PayloadError("body is empty")
        if len(text) > self.cfg.max_text_chars:
            raise PayloadError("body longer than %d characters" % self.cfg.max_text_chars)
        w = self._window(n)
        if not w["open"]:
            raise WindowClosed("the 24-hour customer-service window is closed for this number: "
                               "use an approved template (whatsapp_draft_template)")
        d = self.drafts.create("text", {"kind": "text", "to": n, "body": text})
        return dict(d.preview(), window=w, note="Nothing was sent. Sending needs writes_enabled and approval.")

    def draft_template(self, number, template, language, params=()):
        self._need_enabled()
        n = self._number(number)
        self._check_recipient(n)
        if not isinstance(template, str) or template not in self.cfg.allowed_templates:
            raise TargetNotAllowed("template is not on the allow-list")
        if not isinstance(language, str) or not _LANG.match(language):
            raise PayloadError("language must look like en_US")
        params = list(params or ())
        if len(params) > 10 or any(not isinstance(p, str) for p in params):
            raise PayloadError("params must be up to 10 strings")
        clean_params = []
        for p in params:
            p = strip_invisible(p).strip()
            if not p or len(p) > 1024 or re.search(r"[\n\r\t]|\s{4,}", p):
                raise PayloadError("template parameters must be 1-1024 chars with no newlines, tabs or long gaps")
            clean_params.append(p)
        d = self.drafts.create("template", {"kind": "template", "to": n, "template": template,
                                            "language": language, "params": clean_params})
        return dict(d.preview(), window=self._window(n),
                    note="Nothing was sent. Template must be APPROVED in Meta; category pricing may apply (unverified).")

    def show_draft(self, draft_id):
        return self.drafts.get(draft_id).preview("send")

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- apply (the only write) ---------------------------------------------------------------------------
    def _message_body(self, p):
        if p["kind"] == "text":
            return {"messaging_product": "whatsapp", "recipient_type": "individual", "to": p["to"], "type": "text",
                    "text": {"preview_url": False, "body": p["body"]}}
        tpl = {"name": p["template"], "language": {"code": p["language"]}}
        if p["params"]:
            tpl["components"] = [{"type": "body", "parameters": [{"type": "text", "text": x} for x in p["params"]]}]
        return {"messaging_product": "whatsapp", "recipient_type": "individual", "to": p["to"], "type": "template",
                "template": tpl}

    def apply_draft(self, draft_id, approval=None):
        self._need_enabled()
        if not self.cfg.writes_enabled:
            raise WritesDisabled("sending is disabled (writes_enabled=True is required)")
        if not self.cfg.phone_number_id:
            raise Unsupported("phone_number_id is not configured")
        d = self.drafts.get(draft_id)
        with self.drafts.lock:
            st = d.state.get("send")
            if st == "done":
                raise DraftStateError("draft already sent")
            if st == "sending":
                raise DraftStateError("draft is being sent")
            if st == "unknown":
                raise DraftStateError("a previous attempt has an UNKNOWN outcome: check the WhatsApp Business "
                                      "app/thread manually; create a new draft if it did not arrive")
            p = d.payload
            n = self._number(p["to"])
            self._check_recipient(n)
            if p["kind"] == "text":
                if not self._window(n)["open"]:
                    raise WindowClosed("the 24-hour window has closed since drafting: use a template")
            elif p["template"] not in self.cfg.allowed_templates:
                raise TargetNotAllowed("template is not on the allow-list")
            approver = self.cfg.approver
            if not callable(approver):
                raise ApprovalRequired("no approver configured")
            if approver(draft_id, approval, d.preview("send")) is not True:
                raise ApprovalRequired("approval missing or not valid for this draft")
            keys = (("send_min", self.cfg.send_per_minute, 60), ("send_to:" + n, self.cfg.send_per_recipient_per_day, 86400),
                    ("send_day", self.cfg.send_per_day, 86400))
            for key, lim, win in keys:
                if not self.limiter.check(key, lim, win):
                    raise RateLimited("local send limit reached; retry in about %d s" % self.limiter.retry_after(key, win))
            for key, lim, win in keys:
                self.limiter.hit(key, lim, win)
            d.state["send"] = "sending"
        try:
            resp = self.graph.request("POST", "/%s/%s/messages" % (self.cfg.api_version, self.cfg.phone_number_id),
                                      None, self._message_body(p), write=True)
        except WhatsAppError as e:
            d.state["send"] = "unknown" if e.uncertain else "failed"
            raise
        msgs = resp.get("messages")
        wamid = msgs[0].get("id") if isinstance(msgs, list) and msgs and isinstance(msgs[0], dict) else None
        if not isinstance(wamid, str) or not _WAMID.match(wamid):
            d.state["send"] = "unknown"
            e = ServerError("Meta accepted the request but returned no message id")
            e.uncertain = True
            raise e
        d.state["send"] = "done"
        text = p["body"] if p["kind"] == "text" else "[template:%s]" % p["template"]
        try:
            self.store.add_message(wamid, n, "out", p["kind"], text, int(self._clock()), "accepted")
        except Exception:
            log.error("sent but could not store the outgoing message locally")
        log.info("message sent to %s", mask_number(n))
        return {"sent": True, "wamid": wamid, "to": n, "kind": p["kind"],
                "note": "Accepted by Meta; delivery is reported later by webhook status events."}

    # ---- media (off by default) -----------------------------------------------------------------------------
    def download_media(self, wamid):
        self._need_enabled()
        if not self.cfg.media_download_enabled:
            raise MediaDisabled("media download is disabled (media_download_enabled=True is required)")
        if not self.cfg.media_dir:
            raise MediaDisabled("media_dir is not configured")
        if not isinstance(wamid, str) or not _WAMID.match(wamid):
            raise PayloadError("invalid message id")
        m = self.store.get_message(wamid)
        if not m or m["direction"] != "in" or not m["media_id"]:
            raise NotFound("no stored inbound message with media for that id")
        self._number(m["wa_id"])
        meta = self.graph.request("GET", "/%s/%s" % (self.cfg.api_version, m["media_id"]))
        mime = str(meta.get("mime_type") or "").split(";")[0].strip().lower()
        if mime not in self.cfg.allowed_media_types:
            raise TargetNotAllowed("media type is not allowed")
        size = meta.get("file_size")
        if isinstance(size, int) and not isinstance(size, bool) and size > self.cfg.max_media_bytes:
            raise BadRequest("media larger than the configured cap")
        data = self.graph.download(meta.get("url"), self.cfg.max_media_bytes)
        digest = hashlib.sha256(data).hexdigest()
        declared = meta.get("sha256")
        if isinstance(declared, str) and declared.lower() != digest:
            raise BadRequest("media checksum mismatch; discarded")
        os.makedirs(self.cfg.media_dir, mode=0o700, exist_ok=True)
        name = "wa_%s%s" % (secrets.token_hex(8), _EXT.get(mime, ".bin"))
        fd = os.open(os.path.join(self.cfg.media_dir, name), os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        return wrap(SOURCE, file=name, directory=self.cfg.media_dir, mime=mime, bytes=len(data), sha256=digest,
                    note="Untrusted file. Never open it with a macro-capable app or execute it.")
