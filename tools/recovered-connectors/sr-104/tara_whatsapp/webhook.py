"""Webhook receiver logic (pure functions + WebhookProcessor; the HTTP wiring is in server.py).

- GET  : Meta's one-time verification handshake (hub.mode / hub.verify_token / hub.challenge).
- POST : events. The X-Hub-Signature-256 HMAC-SHA256 of the RAW body (keyed with the app secret) is checked
         in constant time BEFORE the body is parsed. No secret configured -> everything is refused (fail closed).
ASSUMPTION (unverified live): payload shapes follow Meta's public Cloud API webhook docs from memory.
"""
import hashlib
import hmac
import json
import logging
import re
import time

from .errors import WhatsAppError
from .ratelimit import SlidingLimiter
from .redact import mask_number, redact
from .sanitize import clean, normalize_keyword, short, strip_invisible

log = logging.getLogger("tara_whatsapp")

MAX_ITEMS = 100
_CHALLENGE = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_WAMID = re.compile(r"^[A-Za-z0-9_=.\-]{5,200}$")
_NUM = re.compile(r"^\d{8,15}$")
_MEDIA_TYPES = ("image", "audio", "video", "document", "sticker")


def sign(app_secret, body):
    """Return the header value Meta would send. Used by tests and local smoke checks."""
    return "sha256=" + hmac.new(app_secret.encode("utf-8"), body, hashlib.sha256).hexdigest()


def verify_signature(app_secret, body, header):
    """Constant-time check of X-Hub-Signature-256 against the raw body bytes."""
    if not isinstance(app_secret, str) or not app_secret or not isinstance(body, (bytes, bytearray)):
        return False
    if not isinstance(header, str) or not header.startswith("sha256="):
        return False
    got = header[7:].strip().lower()
    if not re.fullmatch(r"[0-9a-f]{64}", got):
        return False
    expected = hmac.new(app_secret.encode("utf-8"), bytes(body), hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, got)


def _get(d, *path):
    for p in path:
        d = d.get(p) if isinstance(d, dict) else None
    return d


class WebhookProcessor:
    def __init__(self, config, store, clock=time.time, limiter=None):
        self.cfg, self.store, self._clock = config, store, clock
        self._limiter = limiter or SlidingLimiter(clock)
        self.stats = {"accepted": 0, "bad_signature": 0, "duplicates": 0, "dropped_unlisted": 0,
                      "optouts": 0, "optins": 0, "statuses": 0, "ignored": 0}

    # ---- secrets (providers are called per request, never cached or logged) ----------------------------
    def _secret(self, provider):
        if not callable(provider):
            return ""
        try:
            s = provider()
        except Exception:
            return ""
        return s.strip() if isinstance(s, str) else ""

    # ---- GET: verification handshake ---------------------------------------------------------------------
    def verify_challenge(self, query):
        """query: dict of str -> str. Returns (status, body_text)."""
        if not self.cfg.enabled:
            return 404, "not found"
        expected = self._secret(self.cfg.verify_token_provider)
        mode, tok, challenge = (query.get("hub.mode"), query.get("hub.verify_token"), query.get("hub.challenge"))
        if not expected or mode != "subscribe" or not isinstance(tok, str):
            return 403, "forbidden"
        if not hmac.compare_digest(expected.encode("utf-8"), tok.encode("utf-8")):
            return 403, "forbidden"
        if not isinstance(challenge, str) or not _CHALLENGE.match(challenge):
            return 400, "bad challenge"
        return 200, challenge

    # ---- POST: events ------------------------------------------------------------------------------------
    def handle_post(self, body, signature_header):
        """Returns (status, body_text). 200 only after verification and storage succeeded."""
        if not self.cfg.enabled:
            return 404, "not found"
        if not self._limiter.hit("webhook", self.cfg.webhook_per_minute, 60):
            return 429, "slow down"
        if len(body) > self.cfg.max_webhook_bytes:
            return 413, "too large"
        secret = self._secret(self.cfg.app_secret_provider)
        if not verify_signature(secret, body, signature_header):
            self.stats["bad_signature"] += 1
            log.warning("webhook rejected: bad or missing signature")
            return 401, "bad signature"
        try:
            payload = json.loads(body.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            return 400, "bad json"
        if not isinstance(payload, dict) or payload.get("object") != "whatsapp_business_account":
            self.stats["ignored"] += 1
            return 200, "ignored"
        try:
            self._process(payload)
        except WhatsAppError as e:
            log.error("webhook processing failed: %s", redact(str(e)))
            return 500, "error"
        except Exception as e:          # storage failure: let Meta retry (inserts are idempotent by wamid)
            log.error("webhook processing failed: %s", type(e).__name__)
            return 500, "error"
        return 200, "ok"

    def handle(self, method, path, query, headers, body=b""):
        """Single entry point used by server.py. Returns (status, content_type, body_bytes)."""
        if path != self.cfg.webhook_path:
            return 404, "text/plain", b"not found"
        method = (method or "").upper()
        if method == "GET":
            st, txt = self.verify_challenge(query or {})
        elif method == "POST":
            h = {str(k).lower(): v for k, v in (headers or {}).items()}
            st, txt = self.handle_post(body, h.get("x-hub-signature-256"))
        else:
            st, txt = 405, "method not allowed"
        return st, "text/plain; charset=utf-8", txt.encode("ascii", "replace")

    # ---- parsing -----------------------------------------------------------------------------------------
    def _process(self, payload):
        n = 0
        for entry in (payload.get("entry") or [])[:MAX_ITEMS]:
            for change in ((entry or {}).get("changes") or [])[:MAX_ITEMS] if isinstance(entry, dict) else []:
                if not isinstance(change, dict) or change.get("field") != "messages":
                    continue
                value = change.get("value")
                if not isinstance(value, dict):
                    continue
                pid = _get(value, "metadata", "phone_number_id")
                if self.cfg.phone_number_id and pid != self.cfg.phone_number_id:
                    self.stats["ignored"] += 1          # another number of the same app
                    continue
                names = {}
                for c in (value.get("contacts") or [])[:MAX_ITEMS]:
                    wa, nm = _get(c, "wa_id"), _get(c, "profile", "name")
                    if isinstance(wa, str) and isinstance(nm, str):
                        names[wa] = nm
                for m in (value.get("messages") or [])[:MAX_ITEMS]:
                    self._message(m, names)
                    n += 1
                for s in (value.get("statuses") or [])[:MAX_ITEMS]:
                    self._status(s)
        self.stats["accepted"] += n

    def _ts(self, raw):
        now = int(self._clock())
        try:
            ts = int(raw)
        except (TypeError, ValueError):
            return now
        if ts <= 0:
            return now
        return min(ts, now)         # never trust a future timestamp (it would extend the 24 h window)

    def _text_of(self, m):
        """Return (mtype, text, media_id, media_mime). Coordinates and shared contacts are NOT stored."""
        t = m.get("type")
        t = t if isinstance(t, str) and re.match(r"^[a-z_]{1,32}$", t) else "unknown"
        cap = self.cfg.max_stored_chars
        if t == "text":
            return t, clean(_get(m, "text", "body"), cap)[0], None, None
        if t == "button":
            return t, clean(_get(m, "button", "text"), cap)[0], None, None
        if t == "interactive":
            it = _get(m, "interactive")
            it = it if isinstance(it, dict) else {}
            reply = it.get("button_reply") or it.get("list_reply") or {}
            return t, clean(reply.get("title") if isinstance(reply, dict) else "", cap)[0], None, None
        if t == "reaction":
            return t, clean(_get(m, "reaction", "emoji"), 16)[0], None, None
        if t in _MEDIA_TYPES:
            node = m.get(t) if isinstance(m.get(t), dict) else {}
            mid, mime = node.get("id"), node.get("mime_type")
            mid = mid if isinstance(mid, str) and re.match(r"^\d{5,30}$", mid) else None
            mime = short(mime, 100) if isinstance(mime, str) else None
            return t, clean(node.get("caption"), cap)[0], mid, mime
        if t == "location":
            return t, "[location shared - coordinates not stored]", None, None
        if t == "contacts":
            return t, "[contact card shared - not stored]", None, None
        return t, "[unsupported message type]", None, None

    def _message(self, m, names):
        if not isinstance(m, dict):
            return
        wa, wamid = m.get("from"), m.get("id")
        if not (isinstance(wa, str) and _NUM.match(wa) and isinstance(wamid, str) and _WAMID.match(wamid)):
            self.stats["ignored"] += 1
            return
        ts = self._ts(m.get("timestamp"))
        mtype, text, media_id, media_mime = self._text_of(m)
        kw = normalize_keyword(text) if mtype in ("text", "button", "interactive") else ""
        # Opt-out is compliance-critical: honoured even for numbers that are not allow-listed.
        if kw in self.cfg.optout_keywords:
            self.store.set_optout(wa, True, ts)
            self.stats["optouts"] += 1
            log.info("opt-out recorded for %s", mask_number(wa))
        elif kw in self.cfg.optin_keywords and self.store.is_opted_out(wa):
            self.store.set_optout(wa, False, ts)
            self.stats["optins"] += 1
            log.info("opt-in recorded for %s", mask_number(wa))
        if not self.cfg.number_allowed(wa):
            self.stats["dropped_unlisted"] += 1
            return
        if self.store.add_message(wamid, wa, "in", mtype, text, ts, "", media_id, media_mime):
            name = names.get(wa)
            if name:
                self.store.set_profile_name(wa, clean(name, 100)[0])
        else:
            self.stats["duplicates"] += 1

    def _status(self, s):
        if not isinstance(s, dict):
            return
        wamid, st = s.get("id"), s.get("status")
        if not (isinstance(wamid, str) and _WAMID.match(wamid) and st in ("sent", "delivered", "read", "failed")):
            return
        self.store.update_status(wamid, st)
        self.stats["statuses"] += 1
        if st != "failed":
            return
        errs = s.get("errors") if isinstance(s.get("errors"), list) else []
        code = errs[0].get("code") if errs and isinstance(errs[0], dict) else None
        log.warning("delivery failed (code %s)", short(code, 12))
        rid = s.get("recipient_id")
        if code == 131050 and isinstance(rid, str) and _NUM.match(rid):     # ASSUMPTION (unverified): user opted out
            self.store.set_optout(rid, True)
            self.stats["optouts"] += 1
