"""Allow-listed, GET-only HTTP layer for Drive v3 with retry/backoff.

transport signature: transport(method, url, headers, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes of body (callers trim/mark truncation).
"""
import inspect
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qs, urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, DriveError,
                     NotFound, RateLimited, ServerError, TransportError)
from .redact import redact

log = logging.getLogger("tara_drive")

API_HOST = "www.googleapis.com"
API_BASE = "https://" + API_HOST
ID_RE = re.compile(r"^[A-Za-z0-9_\-]{1,200}$")
_RESERVED_IDS = {"generateIds", "trash", "emptyTrash", "export"}
_PATHS = [
    re.compile(r"^/drive/v3/files$"),                                  # files.list
    re.compile(r"^/drive/v3/files/([A-Za-z0-9_\-]{1,200})$"),           # files.get (+alt=media)
    re.compile(r"^/drive/v3/files/([A-Za-z0-9_\-]{1,200})/export$"),    # files.export
]
JSON_CAP = 5 * 1024 * 1024
RATE_REASONS = {"rateLimitExceeded", "userRateLimitExceeded", "sharingRateLimitExceeded"}


def check_request(method, url):
    """Raise DisallowedRequest unless this is a GET to an allow-listed Drive v3 endpoint."""
    if str(method).upper() != "GET":
        raise DisallowedRequest("only GET is allowed")
    u = urlsplit(url)
    if u.scheme != "https" or u.netloc != API_HOST or u.fragment or u.username or u.password:
        raise DisallowedRequest("host not allowed")
    for pat in _PATHS:
        m = pat.match(u.path)
        if m:
            if m.groups() and m.group(1) in _RESERVED_IDS:
                raise DisallowedRequest("endpoint not allowed")
            break
    else:
        raise DisallowedRequest("endpoint not allowed")
    alt = parse_qs(u.query).get("alt")
    if alt and (alt != ["media"] or not pat.pattern.endswith(r"{1,200})$")):
        raise DisallowedRequest("alt parameter not allowed")


def urllib_transport(method, url, headers, timeout, max_bytes):
    """Default stdlib transport. Never follows to other hosts (redirects disabled)."""
    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(_NoRedirect)
    req = urllib.request.Request(url, headers=headers, method=method)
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


def _accepts_refresh(fn):
    try:
        ps = inspect.signature(fn).parameters
    except (TypeError, ValueError):
        return False
    return "refresh" in ps or any(p.kind == p.VAR_KEYWORD for p in ps.values())


class DriveHTTP:
    def __init__(self, token_provider, transport=None, sleep=time.sleep, max_retries=3,
                 base_delay=0.5, rand=random.random, timeout=30):
        self._fn = getattr(token_provider, "get_token", None) or token_provider
        if not callable(self._fn):
            raise TypeError("token_provider must be callable or have get_token()")
        self._transport = transport or urllib_transport
        self._sleep, self.max_retries, self.base_delay = sleep, max_retries, base_delay
        self._rand, self.timeout = rand, timeout
        self._secret = None

    def _token(self, refresh):
        try:
            tok = self._fn(refresh=True) if refresh and _accepts_refresh(self._fn) else self._fn()
        except Exception as e:  # message may contain secrets: report type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        self._secret = tok
        return tok

    def _delay(self, attempt, headers):
        d = self.base_delay * (2 ** attempt) + self._rand() * self.base_delay
        try:
            d = max(d, min(float(headers.get("retry-after", 0)), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def request(self, method, path, params=None, max_bytes=JSON_CAP):
        """Perform an allow-listed GET. Returns (headers, body_bytes)."""
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        check_request(method, url)
        token, refreshed, attempt = self._token(False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "*/*", "User-Agent": "tara-drive-ro/0.1"}
            log.debug("drive GET %s", path)  # no headers, no query: nothing secret
            try:
                status, rh, body = self._transport("GET", url, hdrs, self.timeout, max_bytes)
            except TransportError:
                if attempt >= self.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return rh, body
            if status == 401:
                if refreshed:
                    raise AuthRequired("Drive rejected the access token (401) after refresh")
                token, refreshed = self._token(True), True
                continue
            msg, reason = self._parse_error(body)
            retryable = status == 429 or status >= 500 or (status == 403 and reason in RATE_REASONS)
            if retryable:
                if attempt >= self.max_retries:
                    cls = ServerError if status >= 500 else RateLimited
                    raise cls("Drive API %d after %d retries: %s" % (status, attempt, msg))
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            text = "Drive API %d: %s" % (status, msg)
            if status == 403:
                raise AccessDenied(text)
            if status == 404:
                raise NotFound(text)
            if status == 400:
                raise BadRequest(text)
            raise DriveError(text)

    def get_json(self, path, params=None):
        _, body = self.request("GET", path, params, JSON_CAP)
        try:
            return json.loads(body.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise DriveError("Drive returned invalid JSON") from None

    def _parse_error(self, body):
        try:
            err = json.loads(body.decode("utf-8", "replace")).get("error", {})
            reason = (err.get("errors") or [{}])[0].get("reason")
            return self._safe(err.get("message") or "request failed"), reason
        except (ValueError, AttributeError, IndexError, TypeError):
            return "request failed", None
