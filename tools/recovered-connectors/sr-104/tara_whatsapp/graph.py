"""Meta Graph API client for the WhatsApp Business Cloud API. Allow-listed endpoints only, no redirects,
429/Retry-After handling, writes never auto-retried when the outcome is uncertain.

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes. Tests inject a fake transport: no network.
ASSUMPTION (unverified live): endpoint paths, error codes and payload shapes below come from memory of the docs.
"""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, RateLimited,
                     ServerError, TransportError, WhatsAppError)
from .redact import redact

log = logging.getLogger("tara_whatsapp")

API_HOST = "graph.facebook.com"
API_BASE = "https://" + API_HOST
MEDIA_HOST_SUFFIXES = (".fbsbx.com", ".whatsapp.net", ".fbcdn.net")   # ASSUMPTION: where media URLs point
RATE_CODES = frozenset([4, 17, 32, 613, 80007, 130429, 131048, 131056])   # ASSUMPTION (unverified)
AUTH_CODES = frozenset([190, 102, 0])
_ID = r"\d{5,30}"


def classify(method, path, config):
    """Return 'read' or 'write' for an allow-listed request, else raise DisallowedRequest."""
    v = re.escape(config.api_version)
    m = str(method).upper()
    if m == "GET" and config.waba_id and re.match(r"^/%s/%s/message_templates$" % (v, re.escape(config.waba_id)), path):
        return "read"
    if m == "GET" and re.match(r"^/%s/%s$" % (v, _ID), path) and not path.endswith("/messages"):
        return "read"           # media metadata; callers only pass media ids that came from stored messages
    if m == "POST" and config.phone_number_id and re.match(
            r"^/%s/%s/messages$" % (v, re.escape(config.phone_number_id)), path):
        return "write"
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


class GraphHTTP:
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
        except AuthRequired:
            raise
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        tok = tok.strip()
        if re.search(r"\s", tok) or not tok.isascii():
            raise AuthRequired("token has invalid characters")     # header-injection guard
        self._secret = tok
        return tok

    def _delay(self, attempt, headers):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        try:
            d = max(d, min(float(headers.get("retry-after", 0)), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def _hdrs(self, token):
        return {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": "tara-whatsapp/0.1"}

    def request(self, method, path, params=None, body=None, write=False):
        """Perform an allow-listed request and return parsed JSON (dict)."""
        kind = classify(method, path, self.cfg)
        if (kind == "write") != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        token, attempt = self._token(), 0
        hdrs = self._hdrs(token)
        if data is not None:
            hdrs["Content-Type"] = "application/json"
        while True:
            log.debug("graph %s %s", method, path)     # no headers, no query, no body
            try:
                status, rh, raw = self._transport(method, url, dict(hdrs), data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # the request may have reached Meta: never auto-retry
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
            limited = status == 429 or code in RATE_CODES
            # A rate-limited request was NOT processed, so retrying is safe even for writes.
            retry = limited or (not write and status in (500, 502, 503, 504))
            if retry and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            raise self._error(status, code, msg, write, limited)

    def _error(self, status, code, msg, write, limited):
        text = "Graph API %d%s: %s" % (status, (" (code %s)" % code) if code is not None else "", msg)
        if limited:
            return RateLimited(text)
        if status >= 500:
            e = ServerError(text)
            e.uncertain = bool(write)
            return e
        if status == 401 or code in AUTH_CODES:
            return AuthRequired(text)
        if status == 403:
            return AccessDenied(text)
        if status == 404:
            return NotFound(text)
        if status in (400, 409, 422):
            return BadRequest(text)
        return WhatsAppError(text)

    def _json(self, raw):
        if len(raw) > self.cfg.max_response_bytes:
            raise BadRequest("response too large")
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise ServerError("Graph API returned invalid JSON") from None
        if not isinstance(out, dict):
            raise ServerError("Graph API returned unexpected JSON")
        return out

    def _parse_error(self, raw):
        try:
            err = json.loads(raw.decode("utf-8", "replace")).get("error") or {}
            code = err.get("code")
            code = code if isinstance(code, int) and not isinstance(code, bool) else None
            return self._safe(err.get("message") or "request failed"), code
        except (ValueError, AttributeError, TypeError):
            return "request failed", None

    def download(self, url, max_bytes):
        """Fetch media bytes from an https URL on an allow-listed Meta CDN host (token sent only there)."""
        u = urlsplit(url) if isinstance(url, str) else None
        host = (u.hostname or "").lower() if u else ""
        if not u or u.scheme != "https" or u.port not in (None, 443) or u.username or u.password or not any(
                host.endswith(s) for s in MEDIA_HOST_SUFFIXES):
            raise DisallowedRequest("media host not allowed")
        token = self._token()
        try:
            status, rh, raw = self._transport("GET", url, self._hdrs(token), None, self.cfg.timeout, max_bytes)
        except TransportError:
            raise
        if status != 200:
            msg, code = self._parse_error(raw)
            raise self._error(status, code, msg, False, status == 429)
        if len(raw) > max_bytes:
            raise BadRequest("media larger than the configured cap")
        return raw
