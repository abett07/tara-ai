"""RelayService: the policy layer that runs on the Mac. handle() maps (method, path, query, headers, body) to
(status, extra_headers, json_dict). Auth, allow-lists, rate limits, replay protection, size caps live HERE so the HTTP
wrapper (server.py) cannot bypass them. Nothing here talks to the network."""
import hashlib
import hmac
import json
import re
import time

from . import applescript
from .config import check_token, normalize_handle
from .errors import (AccessDenied, AuthRequired, BadRequest, DbError, FeatureDisabled, IMessageError, NotFound,
                     PayloadError, RateLimited, ReplayError, ScriptError, TargetNotAllowed, WritesDisabled)
from .ratelimit import SlidingLimiter
from .redact import mask_handle, redact
from .sanitize import clean, short, strip_invisible, truncate

import logging
log = logging.getLogger("tara_imessage")

VERSION = "0.1.0"
_REQID = re.compile(r"^[0-9a-f]{32}$")
_SHA = re.compile(r"^[0-9a-f]{64}$")
_STATUS = {"auth_required": 401, "access_denied": 403, "target_not_allowed": 403, "feature_disabled": 403,
           "writes_disabled": 403, "not_found": 404, "bad_request": 400, "payload_error": 400, "replay": 409,
           "rate_limited": 429, "db_error": 500, "script_error": 502}


def send_hash(to, text):
    """Canonical hash of what will be sent; the client computes the same value and the relay re-computes it."""
    return hashlib.sha256(json.dumps({"to": to, "text": text}, sort_keys=True, separators=(",", ":"))
                          .encode("utf-8")).hexdigest()


class RelayService:
    def __init__(self, cfg, db, runner=None, clock=time.time, limiter=None):
        self.cfg, self.db, self._clock = cfg, db, clock
        self.runner = runner or applescript.OsascriptRunner(cfg.osascript_timeout)
        self.limiter = limiter or SlidingLimiter(clock)
        self._seen = {}     # request_id -> expiry (replay protection)
        import threading
        self._send_lock = threading.Lock()

    # ---- helpers ----------------------------------------------------------------------------------------------
    def _auth(self, headers):
        if not self.limiter.check("bad_auth", self.cfg.bad_auth_per_minute, 60):
            raise RateLimited("too many failed authentications")
        fn = self.cfg.token_provider
        try:
            want = check_token(fn()) if callable(fn) else None
        except Exception:
            want = None
        got = headers.get("authorization", "")
        ok = False
        if want and isinstance(got, str) and got[:7].lower() == "bearer ":
            ok = hmac.compare_digest(got[7:].strip().encode("utf-8", "replace"), want.encode("utf-8"))
        if not ok:
            self.limiter.hit("bad_auth", self.cfg.bad_auth_per_minute, 60)
            raise AuthRequired("authentication failed")

    def _visible(self, chat):
        if self.cfg.read_all_chats:
            return True
        parts = chat["participants"]
        return bool(parts) and all(self.cfg.handle_allowed(p) for p in parts)

    def _chat_map(self):
        return {c["id"]: c for c in self.db.chats() if self._visible(c)}

    def _limit(self, q):
        try:
            v = int(q.get("limit", 20))
        except (TypeError, ValueError):
            v = 20
        return max(1, min(v, self.cfg.max_results))

    @staticmethod
    def _msg_out(m, cap):
        text, tr = truncate(strip_invisible(m["text"]), cap)
        return {"rowid": m["rowid"], "from_me": m["from_me"], "handle": short(m["handle"], 320), "text": text,
                "truncated": tr, "text_source": m["text_source"], "ts": m["ts"], "service": short(m["service"], 16),
                "has_attachments": m["has_attachments"]}

    # ---- entry point ------------------------------------------------------------------------------------------
    def handle(self, method, path, query, headers, body=b""):
        headers = {str(k).lower(): v for k, v in (headers or {}).items()}
        try:
            if not self.cfg.enabled:
                raise FeatureDisabled("relay is disabled (enabled=True is required)")
            self._auth(headers)
            if not self.limiter.hit("req", self.cfg.request_per_minute, 60):
                raise RateLimited("too many requests")
            return 200, {}, self._route(method, path, query or {}, body)
        except IMessageError as e:
            hdr = {"Retry-After": "60"} if isinstance(e, RateLimited) else {}
            msg = "authentication failed" if isinstance(e, AuthRequired) else redact(str(e))
            return _STATUS.get(e.code, 500), hdr, {"error": {"type": e.code, "message": msg, "uncertain": bool(e.uncertain)}}
        except Exception as e:      # never leak internals
            log.error("relay internal error: %s", type(e).__name__)
            return 500, {}, {"error": {"type": "internal_error", "message": "internal error", "uncertain": False}}

    def _route(self, method, path, q, body):
        if method == "GET" and path == "/v1/health":
            return {"ok": True, "version": VERSION, "writes_enabled": self.cfg.writes_enabled,
                    "read_all_chats": self.cfg.read_all_chats}
        if method == "GET" and path == "/v1/chats":
            return self._chats(self._limit(q))
        m = re.match(r"^/v1/chats/(\d{1,12})/messages$", path)
        if method == "GET" and m:
            return self._read(int(m.group(1)), self._limit(q), q.get("before"))
        if method == "GET" and path == "/v1/search":
            return self._search(q.get("q"), self._limit(q))
        if method == "POST" and path == "/v1/send":
            return self._send(body)
        raise NotFound("no such endpoint")

    # ---- read endpoints ---------------------------------------------------------------------------------------
    def _chats(self, limit):
        out = []
        for c in self.db.chats():
            if not self._visible(c):
                continue
            out.append({"id": c["id"], "identifier": short(c["identifier"], 320), "display_name": short(c["display_name"], 100),
                        "is_group": c["is_group"], "participants": [short(p, 320) for p in c["participants"]][:50],
                        "messages": c["messages"], "last_ts": c["last_ts"]})
            if len(out) >= limit:
                break
        return {"chats": out}

    def _read(self, chat_id, limit, before):
        chat = self._chat_map().get(chat_id)
        if chat is None:
            raise NotFound("no such chat")
        if before is not None:
            try:
                before = int(before)
            except (TypeError, ValueError):
                raise PayloadError("before must be an integer") from None
        msgs, total, cut = [], 0, False
        for r in self.db.messages(chat_id, limit, before):
            o = self._msg_out(r, 1000)
            total += len(o["text"])
            if total > self.cfg.max_total_chars:
                cut = True
                break
            msgs.append(o)
        return {"chat_id": chat_id, "participants": [short(p, 320) for p in chat["participants"]][:50],
                "messages": msgs, "truncated_total": cut}

    def _search(self, query, limit):
        if not isinstance(query, str) or not query.strip() or len(query) > 200:
            raise PayloadError("q must be 1-200 characters")
        needle = strip_invisible(query.strip()).lower()
        vis = self._chat_map()
        res = []
        for r in self.db.recent(self.cfg.scan_limit):
            if r["chat_id"] in vis and needle in strip_invisible(r["text"]).lower():
                o = self._msg_out(r, 300)
                o["chat_id"] = r["chat_id"]
                res.append(o)
                if len(res) >= limit:
                    break
        return {"results": res, "scanned_latest": self.cfg.scan_limit,
                "note": "search covers only the most recent messages (bounded scan); attributedBody text is decoded best-effort"}

    # ---- send -------------------------------------------------------------------------------------------------
    def _send(self, body):
        if not self.cfg.writes_enabled:
            raise WritesDisabled("sending is disabled on the relay (writes_enabled=True is required)")
        if not isinstance(body, (bytes, bytearray)) or len(body) > self.cfg.max_body_bytes:
            raise BadRequest("request body missing or too large")
        try:
            req = json.loads(bytes(body).decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise BadRequest("body is not valid JSON") from None
        if not isinstance(req, dict) or set(req) != {"to", "text", "draft_sha256", "request_id", "ts"}:
            raise BadRequest("body must contain exactly: to, text, draft_sha256, request_id, ts")
        try:
            to = normalize_handle(req["to"])
        except ValueError as e:
            raise PayloadError(str(e)) from None
        if not self.cfg.handle_allowed(to):
            raise TargetNotAllowed("recipient is not on the relay allow-list")
        text = applescript.validate_text(req["text"], self.cfg.max_text_chars)
        if text != req["text"]:
            raise PayloadError("text must already be normalised (no outer whitespace/invisible characters)")
        if not isinstance(req["draft_sha256"], str) or not _SHA.fullmatch(req["draft_sha256"]) or not hmac.compare_digest(
                req["draft_sha256"], send_hash(to, text)):
            raise PayloadError("draft_sha256 does not match recipient and text")
        rid, ts = req["request_id"], req["ts"]
        if not isinstance(rid, str) or not _REQID.fullmatch(rid) or not isinstance(ts, int) or isinstance(ts, bool):
            raise PayloadError("invalid request_id or ts")
        now = self._clock()
        if ts < now - self.cfg.max_request_age or ts > now + 60:
            raise ReplayError("request is too old or from the future")
        keys = (("send_min", self.cfg.send_per_minute, 60), ("send_to:" + to, self.cfg.send_per_recipient_per_day, 86400),
                ("send_day", self.cfg.send_per_day, 86400))
        with self._send_lock:
            self._seen = {k: v for k, v in self._seen.items() if v > now}
            if rid in self._seen:
                raise ReplayError("request_id already used")
            for key, lim, win in keys:
                if not self.limiter.check(key, lim, win):
                    raise RateLimited("send limit reached; retry in about %d s" % self.limiter.retry_after(key, win))
            self._seen[rid] = now + self.cfg.max_request_age + 120
            for key, lim, win in keys:
                self.limiter.hit(key, lim, win)
            argv = applescript.build_send_argv(to, text, self.cfg.osascript_path)
            try:
                rc, out, err = self.runner(argv)
            except ScriptError:
                raise
            except IMessageError:
                raise
            except Exception as e:
                s = ScriptError("osascript runner failed (%s); outcome unknown" % type(e).__name__)
                s.uncertain = True
                raise s from None
        if rc != 0:
            raise ScriptError("Messages.app refused the send: " + redact(strip_invisible(err or out or "unknown error"))[:200])
        log.info("message sent to %s", mask_handle(to))
        return {"sent": True, "state": "handed_to_messages", "to": to, "request_id": rid,
                "note": "Messages.app accepted the script; delivery is NOT confirmed (no read-back)."}
