"""Allow-listed HTTP layer for the Notion API v1 (stdlib only) with pagination-friendly helpers,
429 Retry-After handling and backoff.

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes of body. Tests inject a fake transport: no network.
"""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, NotionError,
                     RateLimited, ServerError, TransportError)
from .redact import redact

log = logging.getLogger("tara_notion")

API_HOST = "api.notion.com"
API_BASE = "https://" + API_HOST
_ID = r"([0-9a-fA-F]{8}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{4}-?[0-9a-fA-F]{12})"
_ID_RE = re.compile("^" + _ID + "$")
# (method, path regex, kind) ; kind "read" or "write". Everything else is refused.
ENDPOINTS = [
    ("GET", re.compile(r"^/v1/users$"), "read"),
    ("GET", re.compile(r"^/v1/users/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/pages/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/databases/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/blocks/" + _ID + "/children$"), "read"),
    ("POST", re.compile(r"^/v1/search$"), "read"),               # POST but read-only
    ("POST", re.compile(r"^/v1/databases/" + _ID + "/query$"), "read"),   # POST but read-only
    ("POST", re.compile(r"^/v1/pages$"), "write"),
    ("PATCH", re.compile(r"^/v1/pages/" + _ID + "$"), "write"),
    ("PATCH", re.compile(r"^/v1/blocks/" + _ID + "/children$"), "write"),
]
JSON_CAP = 4 * 1024 * 1024


def normalize_id(value):
    """Return the dashed 8-4-4-4-12 lowercase form of a Notion id, or raise ValueError."""
    if not isinstance(value, str) or not _ID_RE.match(value.strip()):
        raise ValueError("invalid Notion id")
    h = value.strip().replace("-", "").lower()
    return "%s-%s-%s-%s-%s" % (h[:8], h[8:12], h[12:16], h[16:20], h[20:])


def classify(method, path):
    """Return 'read' or 'write' for an allow-listed request, else raise DisallowedRequest."""
    for m, pat, kind in ENDPOINTS:
        if m == str(method).upper() and pat.match(path):
            return kind
    raise DisallowedRequest("endpoint not allowed")


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Default stdlib transport. Redirects are disabled so credentials never leave the API host."""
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


class NotionHTTP:
    def __init__(self, config, transport=None, sleep=time.sleep, rand=random.random):
        self.cfg = config
        self._transport = transport or urllib_transport
        self._sleep, self._rand = sleep, rand
        self._secret = None

    def _token(self):
        fn = self.cfg.token_provider
        if not callable(fn):
            raise AuthRequired("no token provider configured")
        try:
            tok = fn()
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        self._secret = tok.strip()
        return self._secret

    def _delay(self, attempt, headers):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        try:
            d = max(d, min(float(headers.get("retry-after", 0)), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def request(self, method, path, params=None, body=None, write=False):
        """Perform an allow-listed request and return parsed JSON (dict)."""
        kind = classify(method, path)
        if (kind == "write") != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        u = urlsplit(url)
        if u.scheme != "https" or u.netloc != API_HOST:
            raise DisallowedRequest("host not allowed")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        token, attempt = self._token(), 0
        hdrs = {"Authorization": "Bearer " + token, "Notion-Version": self.cfg.notion_version,
                "Accept": "application/json", "User-Agent": "tara-notion/0.1"}
        if data is not None:
            hdrs["Content-Type"] = "application/json"
        while True:
            log.debug("notion %s %s", method, path)     # no headers, no query, no body
            try:
                status, rh, raw = self._transport(method, url, dict(hdrs), data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # request may have reached Notion: never auto-retry
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return self._json(raw)
            msg, code = self._parse_error(raw)
            # 429: the request was NOT processed, so retrying is safe even for writes.
            retry = status == 429 or (not write and (status in (500, 502, 503, 504) or status == 409))
            if retry and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            text = "Notion API %d%s: %s" % (status, " (%s)" % code if code else "", msg)
            if status == 429:
                raise RateLimited(text)
            if status >= 500 or status == 409:
                e = ServerError(text)
                e.uncertain = bool(write)
                raise e
            if status == 401:
                raise AuthRequired(text)
            if status == 403:
                raise AccessDenied(text)
            if status == 404:
                raise NotFound(text)
            if status == 400:
                raise BadRequest(text)
            raise NotionError(text)

    def _json(self, raw):
        if len(raw) > self.cfg.max_response_bytes:
            raise BadRequest("response too large")
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise ServerError("Notion returned invalid JSON") from None
        if not isinstance(out, dict):
            raise ServerError("Notion returned unexpected JSON")
        return out

    def _parse_error(self, raw):
        try:
            err = json.loads(raw.decode("utf-8", "replace"))
            return self._safe(err.get("message") or "request failed"), err.get("code")
        except (ValueError, AttributeError, TypeError):
            return "request failed", None

    def paginate(self, method, path, params=None, body=None, limit=None, max_pages=50):
        """Follow next_cursor until has_more is false. Returns (results, next_cursor_or_None).
        Stops early (and returns the cursor) once limit results are collected or max_pages is hit."""
        results, cursor, pages = [], None, 0
        base_p, base_b = dict(params or {}), dict(body or {})
        while True:
            p, b = dict(base_p), dict(base_b)
            if cursor:
                (b if method == "POST" else p)["start_cursor"] = cursor
            out = self.request(method, path, params=p or None, body=b if method == "POST" else None)
            results.extend(out.get("results") or [])
            pages += 1
            cursor = out.get("next_cursor") if out.get("has_more") else None
            if not cursor:
                return results, None
            if (limit is not None and len(results) >= limit) or pages >= max_pages:
                return results, cursor
