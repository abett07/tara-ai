"""Allow-listed HTTP layer for Sheets API v4 with quota-aware throttling and retry/backoff.

transport signature: transport(method, url, headers, body_bytes_or_None, timeout, max_bytes)
                     -> (status, headers, body_bytes)   (read at most max_bytes + 1 bytes of body)
Reads use GET and the read token provider. Writes are only possible through send_write(), use the (separate)
write token provider, accept only the four allow-listed write endpoints with valueInputOption=RAW, and are NEVER
retried after an uncertain outcome (5xx, network error): those raise an error flagged uncertain=True.
"""
import collections
import inspect
import json
import logging
import random
import re
import threading
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qs, urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, RateLimited,
                     ServerError, SheetsError, TransportError)
from .redact import redact

log = logging.getLogger("tara_sheets")

API_HOST = "sheets.googleapis.com"
API_BASE = "https://" + API_HOST
_ID = r"([A-Za-z0-9_\-]{10,120})"
_SEG = r"([^/:?#]{1,300})"          # percent-encoded A1 range: no raw '/', ':', '?', '#'
_READ = [re.compile(p) for p in (
    r"^/v4/spreadsheets/%s$" % _ID,
    r"^/v4/spreadsheets/%s/values/%s$" % (_ID, _SEG),
    r"^/v4/spreadsheets/%s/values:batchGet$" % _ID)]
_WRITE = [("POST", re.compile(r"^/v4/spreadsheets/%s/values/%s:append$" % (_ID, _SEG))),
          ("PUT", re.compile(r"^/v4/spreadsheets/%s/values/%s$" % (_ID, _SEG))),
          ("POST", re.compile(r"^/v4/spreadsheets/%s/values/%s:clear$" % (_ID, _SEG))),
          ("POST", re.compile(r"^/v4/spreadsheets/%s:batchUpdate$" % _ID))]
_READ_QS = {"fields", "ranges", "majorDimension", "valueRenderOption", "dateTimeRenderOption"}
_WRITE_QS = {"valueInputOption", "insertDataOption", "includeValuesInResponse"}
JSON_CAP = 5 * 1024 * 1024
MAX_BODY = 2 * 1024 * 1024
RATE_REASONS = {"rateLimitExceeded", "userRateLimitExceeded", "RESOURCE_EXHAUSTED"}


def check_request(method, url, body=None):
    """Return 'read' or 'write', or raise DisallowedRequest. Never touches the network."""
    method = str(method).upper()
    u = urlsplit(url)
    if u.scheme != "https" or u.netloc != API_HOST or u.fragment or u.username or u.password:
        raise DisallowedRequest("host not allowed")
    qs = parse_qs(u.query, keep_blank_values=True)
    if method == "GET":
        if body is not None:
            raise DisallowedRequest("GET must not have a body")
        if not any(p.match(u.path) for p in _READ):
            raise DisallowedRequest("endpoint not allowed")
        if set(qs) - _READ_QS:
            raise DisallowedRequest("query parameter not allowed")
        return "read"
    for m, pat in _WRITE:
        if m == method and pat.match(u.path):
            break
    else:
        raise DisallowedRequest("method/endpoint not allowed")
    if set(qs) - _WRITE_QS:
        raise DisallowedRequest("query parameter not allowed")
    if u.path.endswith(":clear") or u.path.endswith(":batchUpdate"):
        if "valueInputOption" in qs:
            raise DisallowedRequest("query parameter not allowed")
    elif qs.get("valueInputOption") != ["RAW"]:
        raise DisallowedRequest("only valueInputOption=RAW is allowed")
    if "insertDataOption" in qs and qs["insertDataOption"] != ["INSERT_ROWS"]:
        raise DisallowedRequest("insertDataOption not allowed")
    if "includeValuesInResponse" in qs and qs["includeValuesInResponse"] != ["false"]:
        raise DisallowedRequest("includeValuesInResponse not allowed")
    try:
        doc = json.loads((body or b"").decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        raise DisallowedRequest("write body must be JSON") from None
    if u.path.endswith(":batchUpdate"):
        reqs = doc.get("requests") if isinstance(doc, dict) else None
        if (set(doc) != {"requests"} or not isinstance(reqs, list) or len(reqs) != 1
                or not isinstance(reqs[0], dict) or set(reqs[0]) != {"addSheet"}):
            raise DisallowedRequest("batchUpdate may only contain one addSheet request")
    return "write"


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Default stdlib transport. Redirects are never followed."""
    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(_NoRedirect)
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        resp = opener.open(req, timeout=timeout)
    except urllib.error.HTTPError as e:
        try:
            return e.code, dict(e.headers.items()), e.read(65536)
        finally:
            e.close()
    except (urllib.error.URLError, OSError) as e:
        raise TransportError("network error: " + type(e).__name__) from None
    try:
        return resp.status, dict(resp.headers.items()), resp.read(max_bytes + 1)
    except OSError as e:
        raise TransportError("network error: " + type(e).__name__) from None
    finally:
        resp.close()


class RateLimiter:
    """Client-side sliding window so we stay under the per-minute quota (default 50 calls / 60 s; Google's
    documented per-user read/write quota is 60/min - treat that as an assumption and tune)."""

    def __init__(self, max_calls=50, per_seconds=60.0, clock=time.monotonic, sleep=time.sleep):
        self.max_calls, self.per, self._clock, self._sleep = max_calls, per_seconds, clock, sleep
        self._t, self._lock = collections.deque(), threading.Lock()

    def wait(self):
        with self._lock:
            now = self._clock()
            while self._t and now - self._t[0] >= self.per:
                self._t.popleft()
            if len(self._t) >= self.max_calls:
                delay = self.per - (now - self._t[0])
                if delay > 0:
                    self._sleep(delay)
                now = self._clock()
                while self._t and now - self._t[0] >= self.per:
                    self._t.popleft()
            self._t.append(now)


def _accepts_refresh(fn):
    try:
        ps = inspect.signature(fn).parameters
    except (TypeError, ValueError):
        return False
    return "refresh" in ps or any(p.kind == p.VAR_KEYWORD for p in ps.values())


def _as_fn(provider, what):
    if provider is None:
        return None
    fn = getattr(provider, "get_token", None) or provider
    if not callable(fn):
        raise TypeError("%s must be callable or have get_token()" % what)
    return fn


class SheetsHTTP:
    def __init__(self, read_token_provider, write_token_provider=None, transport=None, sleep=time.sleep,
                 max_retries=3, base_delay=0.5, rand=random.random, timeout=30, limiter=None):
        self._rfn = _as_fn(read_token_provider, "read_token_provider")
        if self._rfn is None:
            raise TypeError("read_token_provider is required")
        self._wfn = _as_fn(write_token_provider, "write_token_provider")
        self._transport = transport or urllib_transport
        self._sleep, self.max_retries, self.base_delay = sleep, max_retries, base_delay
        self._rand, self.timeout = rand, timeout
        self._limiter = limiter if limiter is not None else RateLimiter(sleep=sleep)
        self._secrets = set()

    @property
    def can_write(self):
        return self._wfn is not None

    def _token(self, fn, refresh):
        try:
            tok = fn(refresh=True) if refresh and _accepts_refresh(fn) else fn()
        except SheetsError as e:
            raise AuthRequired(redact(str(e), self._secrets)[:200]) from None
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        self._secrets.add(tok)
        return tok

    def _delay(self, attempt, headers):
        d = self.base_delay * (2 ** attempt) + self._rand() * self.base_delay
        try:
            d = max(d, min(float(headers.get("retry-after", 0)), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def _safe(self, text):
        return redact(text, self._secrets)[:300]

    def _parse_error(self, body):
        try:
            err = json.loads(body.decode("utf-8", "replace")).get("error", {})
            reason = (err.get("errors") or [{}])[0].get("reason") or err.get("status")
            return self._safe(err.get("message") or "request failed"), reason
        except (ValueError, AttributeError, IndexError, TypeError):
            return "request failed", None

    def _send(self, method, path, params, body, write, max_bytes=JSON_CAP):
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        if data is not None and len(data) > MAX_BODY:
            raise BadRequest("request body too large")
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        kind = check_request(method, url, data)
        if (kind == "write") != bool(write):
            raise DisallowedRequest("request kind mismatch")
        fn = self._wfn if write else self._rfn
        if fn is None:
            raise AuthRequired("no write token provider configured; writes are impossible")
        token, refreshed, attempt = self._token(fn, False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json",
                    "User-Agent": "tara-sheets/0.1"}
            if data is not None:
                hdrs["Content-Type"] = "application/json; charset=utf-8"
            self._limiter.wait()
            log.debug("sheets %s %s", method, path.split("/values")[0].split(":")[0][:40] + "...")  # no secrets/ranges
            try:
                status, rh, resp = self._transport(method, url, hdrs, data, self.timeout, max_bytes)
            except TransportError as e:
                if write:
                    raise TransportError("network error during a write; outcome unknown: " + self._safe(e),
                                         uncertain=True) from None
                if attempt >= self.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return rh, resp
            if status == 401:
                if refreshed:
                    raise AuthRequired("Sheets rejected the access token (401) after refresh")
                token, refreshed = self._token(fn, True), True
                continue
            msg, reason = self._parse_error(resp)
            rate = status == 429 or (status == 403 and reason in RATE_REASONS)
            if write and status >= 500:
                raise ServerError("Sheets API %d during a write; outcome unknown: %s" % (status, msg), uncertain=True)
            if rate or status >= 500:
                if attempt >= self.max_retries:
                    cls = ServerError if status >= 500 else RateLimited
                    raise cls("Sheets API %d after %d retries: %s" % (status, attempt, msg))
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            text = "Sheets API %d: %s" % (status, msg)
            if status == 403:
                raise AccessDenied(text)
            if status == 404:
                raise NotFound(text)
            if status == 400:
                raise BadRequest(text)
            raise SheetsError(text)

    def _json(self, body, what="Sheets"):
        try:
            return json.loads(body.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise SheetsError("%s returned invalid or oversized JSON; request a smaller range" % what) from None

    def get_json(self, path, params=None):
        _, body = self._send("GET", path, params, None, False)
        if len(body) > JSON_CAP:
            raise SheetsError("response too large; request a smaller range")
        return self._json(body)

    def send_write(self, method, path, params, json_body):
        """Only called by SheetsTools.apply_draft after the approver returned literal True."""
        _, body = self._send(method, path, params, json_body, True)
        return self._json(body) if body else {}
