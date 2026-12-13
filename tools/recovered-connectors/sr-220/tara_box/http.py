"""Allow-listed HTTP layer for Box Content API v2.0.

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes and must NOT follow redirects.
Rules: https only, hosts api.box.com / upload.box.com, explicit endpoint allow-list, GET for reads; POST/PUT/DELETE
only when the caller passes allow_write=True (only the approved-apply path does). 429 + Retry-After is honoured
(the request was not processed, so retrying is safe); 5xx/network errors on a WRITE raise UncertainWrite and are
never retried. Permanent delete, collaborations, users, recursive folder delete are not on the list."""
import inspect
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qs, urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, BoxError, Conflict, DisallowedRequest, NotFound,
                     NotReady, PreconditionFailed, RateLimited, ServerError, TransportError, UncertainWrite)
from .redact import redact
from .sanitize import clean_text

log = logging.getLogger("tara_box")

API_HOST, UPLOAD_HOST = "api.box.com", "upload.box.com"
JSON_CAP = 5 * 1024 * 1024
UA = "tara-box/0.1"
_I = "[0-9]{1,20}"
_RAW_ROUTES = [
    ("GET", API_HOST, r"/2\.0/folders/%s" % _I, False),
    ("GET", API_HOST, r"/2\.0/folders/%s/items" % _I, False),
    ("GET", API_HOST, r"/2\.0/files/%s" % _I, False),
    ("GET", API_HOST, r"/2\.0/files/%s/comments" % _I, False),
    ("GET", API_HOST, r"/2\.0/files/%s/content" % _I, False),
    ("GET", API_HOST, r"/2\.0/search", False),
    ("GET", API_HOST, r"/2\.0/events", False),
    ("POST", API_HOST, r"/2\.0/folders", True),
    ("PUT", API_HOST, r"/2\.0/files/%s" % _I, True),
    ("PUT", API_HOST, r"/2\.0/folders/%s" % _I, True),
    ("DELETE", API_HOST, r"/2\.0/files/%s" % _I, True),      # moves to trash; /trash (permanent) is NOT listed
    ("DELETE", API_HOST, r"/2\.0/folders/%s" % _I, True),    # never with recursive=true (query key not allowed)
    ("POST", API_HOST, r"/2\.0/files/%s/copy" % _I, True),
    ("POST", API_HOST, r"/2\.0/folders/%s/copy" % _I, True),
    ("POST", UPLOAD_HOST, r"/api/2\.0/files/content", True),
    ("POST", UPLOAD_HOST, r"/api/2\.0/files/%s/content" % _I, True),
]
ROUTES = [(m, h, re.compile("^" + p + r"\Z"), w) for m, h, p, w in _RAW_ROUTES]
READ_QUERY = {"fields", "limit", "offset", "marker", "usemarker", "query", "type", "ancestor_folder_ids",
              "file_extensions", "stream_position", "stream_type"}
WRITE_QUERY = {"fields"}
_DL_HOST = re.compile(r"^([a-z0-9\-]+\.)*boxcloud\.com\Z")
_REDIRECTS = (301, 302, 303, 307, 308)


def check_request(method, url, allow_write=False):
    """Raise DisallowedRequest unless (method, url) is an allow-listed Box endpoint."""
    method = str(method).upper()
    u = urlsplit(url)
    if u.scheme != "https" or u.fragment or u.username or u.password or u.port not in (None, 443):
        raise DisallowedRequest("url not allowed")
    for m, host, pat, is_write in ROUTES:
        if m == method and host == u.netloc and pat.match(u.path):
            break
    else:
        raise DisallowedRequest("endpoint not allowed")
    if is_write and not allow_write:
        raise DisallowedRequest("write endpoint requires an approved apply")
    keys = set(parse_qs(u.query, keep_blank_values=True))
    if keys - (READ_QUERY if method == "GET" else WRITE_QUERY if method != "DELETE" else set()):
        raise DisallowedRequest("query parameter not allowed")


def check_download_url(url):
    u = urlsplit(url or "")
    if u.scheme != "https" or u.username or u.password or u.port not in (None, 443) or not _DL_HOST.match(u.hostname or ""):
        raise DisallowedRequest("download redirect host not allowed")
    return url


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Default stdlib transport. Redirects are never followed automatically."""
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


def _accepts_refresh(fn):
    try:
        ps = inspect.signature(fn).parameters
    except (TypeError, ValueError):
        return False
    return "refresh" in ps or any(p.kind == p.VAR_KEYWORD for p in ps.values())


def build_multipart(attributes, data, boundary=None):
    """multipart/form-data body for Box upload: 'attributes' JSON part first, then the 'file' part."""
    attrs = json.dumps(attributes, separators=(",", ":")).encode("ascii")
    while True:
        b = boundary or ("tara" + "%032x" % random.getrandbits(128))
        if b.encode() not in data and b.encode() not in attrs:
            break
        boundary = None
    head = ('--%s\r\nContent-Disposition: form-data; name="attributes"\r\n\r\n' % b).encode() + attrs
    mid = ('\r\n--%s\r\nContent-Disposition: form-data; name="file"; filename="upload.bin"\r\n'
           'Content-Type: application/octet-stream\r\n\r\n' % b).encode()
    return "multipart/form-data; boundary=" + b, head + mid + data + ("\r\n--%s--\r\n" % b).encode()


class BoxHTTP:
    def __init__(self, token_provider, transport=None, sleep=time.sleep, max_retries=3, base_delay=0.5,
                 rand=random.random, timeout=30, max_retry_after=60.0):
        self._fn = getattr(token_provider, "get_token", None) or token_provider
        if not callable(self._fn):
            raise TypeError("token_provider must be callable or have get_token()")
        self._transport = transport or urllib_transport
        self._sleep, self.max_retries, self.base_delay = sleep, max_retries, base_delay
        self._rand, self.timeout, self.max_retry_after = rand, timeout, max_retry_after
        self._secret = None

    def __repr__(self):
        return "BoxHTTP()"

    def _token(self, refresh):
        try:
            tok = self._fn(refresh=True) if refresh and _accepts_refresh(self._fn) else self._fn()
        except Exception as e:  # the message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        self._secret = tok
        return tok

    @staticmethod
    def _retry_after(headers):
        try:
            return max(0.0, float(headers.get("retry-after")))
        except (TypeError, ValueError):
            return None

    def _delay(self, attempt, headers):
        d = self.base_delay * (2 ** attempt) + self._rand() * self.base_delay
        ra = self._retry_after(headers)
        return max(d, ra) if ra is not None else d

    def _safe(self, text, n=300):
        return redact(clean_text(text, n) or "", [self._secret] if self._secret else ())

    def error_for(self, status, headers, body):
        code = msg = None
        try:
            err = json.loads(body.decode("utf-8", "replace"))
            code, msg = err.get("code"), err.get("message")
        except (ValueError, AttributeError):
            pass
        text = "Box API %d%s: %s" % (status, " " + self._safe(code, 60) if code else "", self._safe(msg or "request failed"))
        if status == 401:
            return AuthRequired(text)
        if status == 403:
            return AccessDenied(text)
        if status == 404:
            return NotFound(text)
        if status == 409:
            return Conflict(text)
        if status == 412:
            return PreconditionFailed(text)
        if status == 400:
            return BadRequest(text)
        return BoxError(text)

    def request(self, method, path, params=None, body=None, headers=None, host=API_HOST, max_bytes=JSON_CAP,
                allow_write=False):
        """Perform an allow-listed request. Returns (status, lower-cased headers, body_bytes)."""
        method = method.upper()
        url = "https://" + host + path + ("?" + urlencode(params) if params else "")
        check_request(method, url, allow_write)
        is_write = method != "GET"
        token, refreshed, attempt = self._token(False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": UA}
            hdrs.update(headers or {})
            log.debug("box %s %s", method, path)  # no headers, no query, no body: nothing secret
            try:
                status, rh, rbody = self._transport(method, url, hdrs, body, self.timeout, max_bytes)
            except TransportError:
                if is_write:
                    raise UncertainWrite("network error during a write; outcome unknown, not retried") from None
                if attempt >= self.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300 and not (status == 202 and not is_write):
                return status, rh, rbody
            if method == "GET" and status in _REDIRECTS:
                return status, rh, rbody
            if status == 401:
                if refreshed:
                    raise AuthRequired("Box rejected the access token (401) after refresh")
                token, refreshed = self._token(True), True
                continue
            if status == 429 or status == 202:
                ra = self._retry_after(rh)
                if status == 429 and ra is not None and ra > self.max_retry_after:
                    raise RateLimited("Box API 429; Retry-After %ds is too long to wait" % ra, retry_after=ra)
                if attempt >= self.max_retries:
                    if status == 202:
                        raise NotReady("Box is still preparing the content (202)")
                    raise RateLimited("Box API 429 after %d retries" % attempt, retry_after=ra)
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            if status >= 500:
                if is_write:
                    raise UncertainWrite("Box API %d during a write; outcome unknown, not retried" % status)
                if attempt >= self.max_retries:
                    raise ServerError("Box API %d after %d retries" % (status, attempt))
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            raise self.error_for(status, rh, rbody)

    def get_json(self, path, params=None):
        status, _, body = self.request("GET", path, params)
        if status != 200:
            raise BoxError("unexpected Box response status %d" % status)
        try:
            data = json.loads(body.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise BoxError("Box returned invalid JSON") from None
        if not isinstance(data, dict):
            raise BoxError("Box returned unexpected JSON")
        return data

    def write_json(self, method, path, payload=None, params=None, etag=None, host=API_HOST):
        """Approved write with a JSON body (or none) and optional If-Match. Returns parsed JSON (or {})."""
        hdrs = {}
        body = None
        if payload is not None:
            body = json.dumps(payload).encode("utf-8")
            hdrs["Content-Type"] = "application/json"
        if etag:
            hdrs["If-Match"] = etag
        status, _, rb = self.request(method, path, params, body, hdrs, host, allow_write=True)
        if not rb:
            return {}
        try:
            return json.loads(rb.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise UncertainWrite("write answered with unreadable JSON; outcome unknown") from None

    def upload(self, path, attributes, data, sha1_hex, etag=None):
        ctype, body = build_multipart(attributes, data)
        hdrs = {"Content-Type": ctype, "Content-MD5": sha1_hex}  # Box uses SHA-1 hex in Content-MD5 for uploads
        if etag:
            hdrs["If-Match"] = etag
        status, _, rb = self.request("POST", path, None, body, hdrs, UPLOAD_HOST, allow_write=True)
        try:
            return json.loads(rb.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise UncertainWrite("upload answered with unreadable JSON; outcome unknown") from None

    def download(self, file_id, max_bytes):
        """GET /files/{id}/content -> redirect to a boxcloud.com URL, fetched WITHOUT the Authorization header."""
        status, rh, body = self.request("GET", "/2.0/files/%s/content" % file_id, max_bytes=max_bytes + 1)
        if status == 200:
            return rh, body
        if status not in _REDIRECTS or not rh.get("location"):
            raise BoxError("unexpected download response status %d" % status)
        url = check_download_url(rh["location"])
        attempt = 0
        while True:
            try:
                st, h2, b2 = self._transport("GET", url, {"User-Agent": UA}, None, self.timeout, max_bytes + 1)
            except TransportError:
                if attempt >= self.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            h2 = {str(k).lower(): v for k, v in (h2 or {}).items()}
            if st == 200:
                return h2, b2
            if st == 429 and attempt < self.max_retries and (self._retry_after(h2) or 0) <= self.max_retry_after:
                self._sleep(self._delay(attempt, h2))
                attempt += 1
                continue
            raise self.error_for(st, h2, b2)
