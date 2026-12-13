"""Allow-listed HTTP layer for the Canva Connect REST API (stdlib only).

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes. Tests inject a fake transport: no network.
Request kinds: "read" (GET), "job" (POST /exports: starts a render job, changes nothing in the account),
"write" (changes the account; never auto-retried after an uncertain failure).
"""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, CanvaError, DisallowedRequest, ExportError, NotFound,
                     RateLimited, ServerError, TransportError)
from .redact import redact

log = logging.getLogger("tara_canva")

API_HOST = "api.canva.com"
API_BASE = "https://" + API_HOST + "/rest"
_ID = r"([A-Za-z0-9_\-]{1,50})"
ID_RE = re.compile("^" + _ID + "$")
ENDPOINTS = [
    ("GET", re.compile(r"^/v1/designs$"), "read"),
    ("GET", re.compile(r"^/v1/designs/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/folders/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/folders/" + _ID + "/items$"), "read"),
    ("GET", re.compile(r"^/v1/brand-templates$"), "read"),
    ("GET", re.compile(r"^/v1/brand-templates/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/brand-templates/" + _ID + "/dataset$"), "read"),
    ("GET", re.compile(r"^/v1/exports/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/autofills/" + _ID + "$"), "read"),
    ("GET", re.compile(r"^/v1/asset-uploads/" + _ID + "$"), "read"),
    ("POST", re.compile(r"^/v1/exports$"), "job"),
    ("POST", re.compile(r"^/v1/designs$"), "write"),
    ("POST", re.compile(r"^/v1/autofills$"), "write"),
    ("POST", re.compile(r"^/v1/asset-uploads$"), "write"),
    ("POST", re.compile(r"^/v1/folders$"), "write"),
    ("POST", re.compile(r"^/v1/folders/move$"), "write"),
]


def valid_id(value):
    """Return value if it looks like a Canva id (1..50 of A-Z a-z 0-9 _ -), else raise ValueError."""
    if not isinstance(value, str) or not ID_RE.match(value):
        raise ValueError("invalid Canva id")
    return value


def classify(method, path):
    """Return 'read', 'job' or 'write' for an allow-listed request, else raise DisallowedRequest."""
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


class CanvaHTTP:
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
        except CanvaError:
            raise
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

    def _exchange(self, method, url, hdrs, data, kind, max_bytes, hint=""):
        """Send with retry policy; return (headers, raw) on 2xx or raise a mapped CanvaError.
        429 is always retried (request not processed); 5xx/transport only for non-write, non-job requests."""
        attempt, may_have_effect = 0, kind in ("write", "job")
        while True:
            log.debug("canva %s %s", method, urlsplit(url).path)     # no headers, query or body
            try:
                status, rh, raw = self._transport(method, url, dict(hdrs), data, self.cfg.timeout, max_bytes)
            except TransportError as e:
                if may_have_effect:
                    e.uncertain = kind == "write"
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return rh, raw
            msg, code = self._parse_error(raw)
            retry = status == 429 or (not may_have_effect and status in (500, 502, 503, 504))
            if retry and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            text = "Canva API %d%s: %s%s" % (status, " (%s)" % code if code else "", msg, hint if status == 403 else "")
            if status == 429:
                raise RateLimited(text)
            if status >= 500:
                e = ServerError(text)
                e.uncertain = kind == "write"
                raise e
            if status == 401:
                raise AuthRequired(text)
            if status == 403:
                raise AccessDenied(text)
            if status == 404:
                raise NotFound(text)
            if status in (400, 409, 422):
                raise BadRequest(text)
            raise CanvaError(text)

    def request(self, method, path, params=None, body=None, kind="read", raw_body=None, extra_headers=None):
        """Perform an allow-listed request and return parsed JSON (dict). `kind` must match the endpoint."""
        actual = classify(method, path)
        if actual != kind:
            raise DisallowedRequest("request kind does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        u = urlsplit(url)
        if u.scheme != "https" or u.netloc != API_HOST:
            raise DisallowedRequest("host not allowed")
        if raw_body is not None:
            data, ctype = bytes(raw_body), "application/octet-stream"
        elif body is not None:
            data, ctype = json.dumps(body, separators=(",", ":")).encode("utf-8"), "application/json"
        else:
            data, ctype = None, None
        hdrs = {"Authorization": "Bearer " + self._token(), "Accept": "application/json",
                "User-Agent": "tara-canva/0.1"}
        if ctype:
            hdrs["Content-Type"] = ctype
        for k, v in (extra_headers or {}).items():
            if k.lower() not in ("authorization", "host"):
                hdrs[k] = v
        hint = " (brand templates and autofill may need a paid Canva plan or scope; ASSUMPTION)" \
            if ("brand-templates" in path or "autofills" in path) else ""
        _h, raw = self._exchange(method, url, hdrs, data, kind, self.cfg.max_response_bytes, hint)
        try:
            return self._json(raw)
        except CanvaError as e:      # a 2xx we cannot read: a write may have happened
            e.uncertain = e.uncertain or kind == "write"
            raise

    def download(self, url, max_bytes):
        """GET a pre-signed export URL. https only, host must end with an allowed suffix, NO credentials sent,
        no redirects, body capped at max_bytes. Returns bytes."""
        try:
            u = urlsplit(url) if isinstance(url, str) else None
            host = (u.hostname or "").lower() if u else ""
            port = u.port if u else None
        except ValueError:
            u, host, port = None, "", None
        if (u is None or u.scheme != "https" or u.username or u.password or port not in (None, 443)
                or not any(host.endswith(s) and len(host) > len(s) for s in self.cfg.download_host_suffixes)):
            raise ExportError("download URL host is not allowed")
        _h, raw = self._exchange("GET", url, {"Accept": "*/*", "User-Agent": "tara-canva/0.1"}, None, "read",
                                 max_bytes)
        if len(raw) > max_bytes:
            raise ExportError("download exceeds the size cap")
        return raw

    def _json(self, raw):
        if len(raw) > self.cfg.max_response_bytes:
            raise BadRequest("response too large")
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise ServerError("Canva returned invalid JSON") from None
        if not isinstance(out, dict):
            raise ServerError("Canva returned unexpected JSON")
        return out

    def _parse_error(self, raw):
        try:
            err = json.loads(raw.decode("utf-8", "replace"))
            return self._safe(err.get("message") or "request failed"), self._safe(err.get("code") or "")[:60] or None
        except (ValueError, AttributeError, TypeError):
            return "request failed", None
