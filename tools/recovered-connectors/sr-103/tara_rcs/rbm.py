"""Client for the Google RCS Business Messaging (RBM) API. Allow-listed endpoints only, no redirects,
429/Retry-After handling, writes never auto-retried when the outcome is uncertain.

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
Tests inject a fake transport: no network.
ASSUMPTION (unverified live): host, paths, query parameters and error shapes come from memory of the docs.
  GET  /v1/phones/{msisdn}/capability?requestId=...          (read: is this number RCS-reachable for the agent)
  POST /v1/phones/{msisdn}/agentMessages?messageId=&agentId= (write: send a message)
  POST /v1/phones/{msisdn}/testers                           (write: invite a tester; body {"agentId": ...})
"""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode

from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, RateLimited, RcsError,
                     ServerError, TransportError)
from .redact import redact

log = logging.getLogger("tara_rcs")

API_HOST = "rcsbusinessmessaging.googleapis.com"
API_BASE = "https://" + API_HOST
_PHONE = r"%2B[1-9]\d{7,14}"


def classify(method, path):
    """Return 'read' or 'write' for an allow-listed request, else raise DisallowedRequest."""
    m = str(method).upper()
    if m == "GET" and re.match(r"^/v1/phones/%s/capability\Z" % _PHONE, path):
        return "read"
    if m == "POST" and re.match(r"^/v1/phones/%s/(agentMessages|testers)\Z" % _PHONE, path):
        return "write"
    raise DisallowedRequest("endpoint not allowed")


def phone_path(number, leaf):
    """'+15551230001' -> '/v1/phones/%2B15551230001/<leaf>'"""
    return "/v1/phones/%%2B%s/%s" % (number.lstrip("+"), leaf)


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


class RbmHTTP:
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
        except RcsError:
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

    def request(self, method, path, params=None, body=None, write=False):
        """Perform an allow-listed request and return parsed JSON (dict). An empty 2xx body returns {}."""
        kind = classify(method, path)
        if (kind == "write") != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        attempt, reauth = 0, False
        while True:
            token = self._token()
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": "tara-rcs/0.1"}
            if data is not None:
                hdrs["Content-Type"] = "application/json"
            log.debug("rbm %s %s", method, kind)     # no headers, no query, no body, no number
            try:
                status, rh, raw = self._transport(method, url, hdrs, data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # the request may have reached Google: never auto-retry
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return self._json(raw)
            if 300 <= status < 400:
                raise BadRequest("redirect refused (credentials are never sent to another host)")
            msg, code = self._parse_error(raw)
            if status == 401 and not reauth and hasattr(self.cfg.token_provider, "invalidate"):
                reauth = True           # an unauthenticated request was NOT processed: one retry is safe
                self.cfg.token_provider.invalidate()
                continue
            limited = status == 429 or code == "RESOURCE_EXHAUSTED"
            retry = limited or (not write and status in (500, 502, 503, 504))
            if retry and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            raise self._error(status, code, msg, write, limited)

    def _error(self, status, code, msg, write, limited):
        text = "RBM API %d%s: %s" % (status, (" (%s)" % code) if code else "", msg)
        if limited:
            return RateLimited(text)
        if status >= 500:
            e = ServerError(text)
            e.uncertain = bool(write)
            return e
        if status == 401 or code == "UNAUTHENTICATED":
            return AuthRequired(text)
        if status == 403 or code == "PERMISSION_DENIED":
            return AccessDenied(text)
        if status == 404:
            return NotFound(text)
        if status in (400, 409, 422):
            return BadRequest(text)
        return RcsError(text)

    def _json(self, raw):
        if len(raw) > self.cfg.max_response_bytes:
            raise BadRequest("response too large")
        if not raw.strip():
            return {}
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise ServerError("RBM API returned invalid JSON") from None
        if not isinstance(out, dict):
            raise ServerError("RBM API returned unexpected JSON")
        return out

    def _parse_error(self, raw):
        try:
            err = json.loads(raw.decode("utf-8", "replace")).get("error") or {}
            st = err.get("status")
            st = st if isinstance(st, str) and re.match(r"^[A-Z_]{3,40}\Z", st) else None
            return self._safe(err.get("message") or "request failed"), st
        except (ValueError, AttributeError, TypeError):
            return "request failed", None
