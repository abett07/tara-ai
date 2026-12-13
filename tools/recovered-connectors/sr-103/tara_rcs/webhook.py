"""Inbound RBM webhook logic (pure functions + WebhookProcessor; the HTTP wiring is in server.py).

ASSUMPTIONS (unverified live; confirm against Google's RBM webhook docs before going live):
- Events arrive by POST as JSON, either a Pub/Sub-style envelope {"message": {"data": <base64 JSON>, "messageId":..}}
  or the bare event object.
- Authenticity: header X-Goog-Signature = base64(HMAC-SHA512(secret, payload)). payload is the raw body
  (signature_mode "body") or the message.data string (mode "data"). No secret configured -> everything is refused.
- Verification handshake: a POST {"clientToken": "...", "secret": "..."} is answered with {"secret": "..."}.
- Event fields: agentId, senderPhoneNumber, messageId, sendTime, text | suggestionResponse | userFile | location,
  or eventType DELIVERED / READ / IS_TYPING.
Dedupe: messages are keyed by messageId; a retry of the same event is a no-op (still answered 200).
"""
import base64
import binascii
import calendar
import hashlib
import hmac
import json
import logging
import re
import time

from .config import normalize_number
from .errors import RcsError
from .ratelimit import SlidingLimiter
from .redact import mask_number, redact
from .sanitize import clean, normalize_keyword, short

log = logging.getLogger("tara_rcs")

_MSG_ID = re.compile(r"^[A-Za-z0-9_=.:\-]{1,200}\Z")
_SECRET_ECHO = re.compile(r"^[A-Za-z0-9_\-]{1,128}\Z")
_TIME = re.compile(r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.\d+)?Z\Z")


def sign(secret, payload):
    """Return the header value an honest sender would produce (used by tests and local smoke checks)."""
    if isinstance(payload, str):
        payload = payload.encode("utf-8")
    return base64.b64encode(hmac.new(secret.encode("utf-8"), payload, hashlib.sha512).digest()).decode("ascii")


def verify_signature(secret, payload, header):
    """Constant-time check of X-Goog-Signature against the payload bytes."""
    if not isinstance(secret, str) or not secret or not isinstance(payload, (bytes, bytearray)):
        return False
    if not isinstance(header, str) or not re.fullmatch(r"[A-Za-z0-9+/]{86}==", header.strip()):
        return False
    expected = hmac.new(secret.encode("utf-8"), bytes(payload), hashlib.sha512).digest()
    try:
        got = base64.b64decode(header.strip(), validate=True)
    except (binascii.Error, ValueError):
        return False
    return hmac.compare_digest(expected, got)


def parse_time(raw, now):
    """RFC 3339 'Z' timestamps -> epoch seconds. Never returns a future time (it could skew retention)."""
    m = _TIME.match(raw) if isinstance(raw, str) else None
    if not m:
        return now
    try:
        ts = calendar.timegm(tuple(int(x) for x in m.groups()) + (0, 0, 0))
    except (ValueError, OverflowError):
        return now
    return now if ts <= 0 else min(ts, now)


def _get(d, *path):
    for p in path:
        d = d.get(p) if isinstance(d, dict) else None
    return d


class WebhookProcessor:
    def __init__(self, config, store, clock=time.time, limiter=None):
        self.cfg, self.store, self._clock = config, store, clock
        self._limiter = limiter or SlidingLimiter(clock)
        self.stats = {"accepted": 0, "bad_signature": 0, "duplicates": 0, "dropped_unlisted": 0, "optouts": 0,
                      "optins": 0, "statuses": 0, "ignored": 0, "handshakes": 0}

    def _secret(self, provider):
        """Providers are called per request, never cached or logged."""
        if not callable(provider):
            return ""
        try:
            s = provider()
        except Exception:
            return ""
        return s.strip() if isinstance(s, str) else ""

    # ---- entry points --------------------------------------------------------------------------------------
    def handle(self, method, path, query, headers, body=b""):
        """Single entry point used by server.py. Returns (status, content_type, body_bytes)."""
        if path != self.cfg.webhook_path:
            return 404, "text/plain", b"not found"
        if (method or "").upper() != "POST":
            return 405, "text/plain", b"method not allowed"
        h = {str(k).lower(): v for k, v in (headers or {}).items()}
        st, txt, ctype = self.handle_post(body, h.get("x-goog-signature"))
        return st, ctype, txt.encode("ascii", "replace")

    def handle_post(self, body, signature_header):
        """Returns (status, body_text, content_type). 200 only after verification and storage succeeded."""
        plain = "text/plain; charset=utf-8"
        if not self.cfg.enabled:
            return 404, "not found", plain
        if not self._limiter.hit("webhook", self.cfg.webhook_per_minute, 60):
            return 429, "slow down", plain
        if not isinstance(body, (bytes, bytearray)) or len(body) > self.cfg.max_webhook_bytes:
            return 413, "too large", plain
        payload = self._json(body)
        if self._verified(body, payload, signature_header):
            if not isinstance(payload, dict):
                return 400, "bad json", plain
            try:
                self._process(payload)
            except RcsError as e:
                log.error("webhook processing failed: %s", redact(str(e)))
                return 500, "error", plain
            except Exception as e:      # storage failure: let the sender retry (inserts are idempotent)
                log.error("webhook processing failed: %s", type(e).__name__)
                return 500, "error", plain
            return 200, "ok", plain
        hs = self._handshake(payload)
        if hs is not None:
            self.stats["handshakes"] += 1
            return 200, hs, "application/json"
        self.stats["bad_signature"] += 1
        log.warning("webhook rejected: bad or missing signature")
        return 401, "bad signature", plain

    @staticmethod
    def _json(body):
        try:
            return json.loads(bytes(body).decode("utf-8"))
        except (ValueError, UnicodeDecodeError, RecursionError):
            return None

    def _verified(self, body, payload, header):
        secret = self._secret(self.cfg.webhook_secret_provider)
        if self.cfg.signature_mode == "data":
            data = _get(payload, "message", "data")
            if not isinstance(data, str):
                return False
            return verify_signature(secret, data.encode("utf-8"), header)
        return verify_signature(secret, body, header)

    def _handshake(self, payload):
        """Unsigned verification handshake: only answers when clientToken matches (constant time)."""
        if not isinstance(payload, dict) or "message" in payload or "senderPhoneNumber" in payload:
            return None
        tok, echo = payload.get("clientToken"), payload.get("secret")
        expected = self._secret(self.cfg.client_token_provider)
        if not expected or not isinstance(tok, str) or not hmac.compare_digest(expected.encode("utf-8"),
                                                                              tok.encode("utf-8")):
            return None
        if not isinstance(echo, str) or not _SECRET_ECHO.match(echo):
            return None
        return json.dumps({"secret": echo})

    # ---- parsing -------------------------------------------------------------------------------------------
    def _event_of(self, payload):
        """Unwrap the Pub/Sub-style envelope. Returns an event dict or None."""
        env = payload.get("message")
        if env is None:
            return payload
        data = env.get("data") if isinstance(env, dict) else None
        if not isinstance(data, str) or len(data) > self.cfg.max_webhook_bytes:
            return None
        try:
            ev = json.loads(base64.b64decode(data, validate=True).decode("utf-8"))
        except (ValueError, binascii.Error, UnicodeDecodeError, RecursionError):
            return None
        return ev if isinstance(ev, dict) else None

    def _process(self, payload):
        ev = self._event_of(payload)
        if ev is None:
            self.stats["ignored"] += 1
            return
        if self.cfg.agent_id and ev.get("agentId") != self.cfg.agent_id:
            self.stats["ignored"] += 1          # another agent of the same project
            return
        mid, kind = ev.get("messageId"), ev.get("eventType")
        if not (isinstance(mid, str) and _MSG_ID.match(mid)):
            self.stats["ignored"] += 1
            return
        if kind in ("DELIVERED", "READ"):
            if self.store.update_status(mid, kind.lower()):
                self.stats["statuses"] += 1
            return
        if kind is not None:
            self.stats["ignored"] += 1          # IS_TYPING and anything unknown
            return
        try:
            number = normalize_number(ev.get("senderPhoneNumber"))
        except ValueError:
            self.stats["ignored"] += 1
            return
        self._message(ev, mid, number)

    def _content(self, ev):
        """Return (mtype, text). Coordinates and file contents are NOT stored."""
        cap = self.cfg.max_stored_chars
        if "text" in ev:
            return "text", clean(ev.get("text"), cap)[0]
        sr = ev.get("suggestionResponse")
        if isinstance(sr, dict):
            return "suggestion_response", clean(sr.get("text"), cap)[0]
        if isinstance(ev.get("userFile"), dict):
            mime = short(_get(ev, "userFile", "payload", "mimeType"), 100) or "unknown"
            return "file", "[file shared (%s) - not downloaded or stored]" % mime
        if "location" in ev:
            return "location", "[location shared - coordinates not stored]"
        return "unknown", "[unsupported message type]"

    def _message(self, ev, mid, number):
        now = int(self._clock())
        ts = parse_time(ev.get("sendTime"), now)
        mtype, text = self._content(ev)
        kw = normalize_keyword(text) if mtype in ("text", "suggestion_response") else ""
        # Opt-out is compliance-critical: honoured even for numbers that are not allow-listed.
        if kw in self.cfg.optout_keywords:
            self.store.set_optout(number, ts)
            self.stats["optouts"] += 1
            log.info("opt-out recorded for %s", mask_number(number))
        elif kw in self.cfg.optin_keywords and self.cfg.number_allowed(number):
            self.store.clear_optout(number, "inbound keyword", ts)
            self.stats["optins"] += 1
            log.info("opt-in recorded for %s", mask_number(number))
        if not self.cfg.number_allowed(number):
            self.stats["dropped_unlisted"] += 1
            return
        if self.store.add_message(mid, number, "in", mtype, text, ts):
            self.stats["accepted"] += 1
        else:
            self.stats["duplicates"] += 1
