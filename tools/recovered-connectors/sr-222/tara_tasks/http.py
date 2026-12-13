"""Allow-listed JSON-over-HTTPS layer shared by the Asana and Linear adapters (stdlib only).

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes. Tests inject a fake transport: no network.

Rate limits: 429 (or a provider hook such as Linear's RATELIMITED error) means the request was NOT processed,
so it is retried after Retry-After / reset-header / backoff (capped); a wait over MAX_WAIT raises RateLimited
carrying retry_after instead of sleeping. Writes that fail with a network error or 5xx are NEVER retried
(outcome uncertain).
"""
import json
import logging
import random
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, RateLimited,
                     ServerError, TasksError, TransportError)
from .redact import redact

log = logging.getLogger("tara_tasks")
MAX_WAIT = 60.0
_CODES = {"AUTHENTICATION_ERROR": AuthRequired, "FORBIDDEN": AccessDenied, "RATELIMITED": RateLimited,
          "NOT_FOUND": NotFound, "INVALID_INPUT": BadRequest}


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


def map_error(status, code, text, write=False):
    """Build the typed exception for an HTTP status or a provider error code (message already redacted)."""
    cls = _CODES.get(code)
    if cls is None:
        cls = {401: AuthRequired, 402: AccessDenied, 403: AccessDenied, 404: NotFound, 400: BadRequest,
               422: BadRequest, 429: RateLimited}.get(status)
    if cls is None:
        cls = ServerError if (status or 0) >= 500 else TasksError
    e = cls(text)
    if cls is ServerError:
        e.uncertain = bool(write)
    return e


class JsonHttp:
    """host: exact API host. endpoints: [(METHOD, compiled path regex, kind)] with kind 'read', 'write' or
    'any' (GraphQL: the adapter checks the document kind). auth_headers(token) -> dict."""

    def __init__(self, config, name, host, base_path, endpoints, token_provider, auth_headers, transport=None,
                 sleep=time.sleep, rand=random.random, clock=time.time, rate_limit_hook=None, reset_header=None):
        self.cfg, self.name, self.host, self.base_path = config, name, host, base_path
        self.endpoints, self._token_provider, self._auth = endpoints, token_provider, auth_headers
        self._transport = transport or urllib_transport
        self._sleep, self._rand, self._clock = sleep, rand, clock
        self._hook, self._reset_header = rate_limit_hook, reset_header
        self._secret = None

    def classify(self, method, path):
        for m, pat, kind in self.endpoints:
            if m == str(method).upper() and pat.match(path):
                return kind
        raise DisallowedRequest("endpoint not allowed")

    def _token(self):
        fn = self._token_provider
        if not callable(fn):
            raise AuthRequired("no token provider configured for " + self.name)
        try:
            tok = fn()
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        self._secret = tok.strip()
        return self._secret

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def _wait_hint(self, headers):
        """Seconds the server asked us to wait (Retry-After seconds, or an epoch-ms reset header), or None."""
        try:
            if "retry-after" in headers:
                return max(0.0, float(headers["retry-after"]))
        except (TypeError, ValueError):
            pass
        try:
            if self._reset_header and self._reset_header in headers:
                return max(0.0, float(headers[self._reset_header]) / 1000.0 - self._clock())
        except (TypeError, ValueError):
            pass
        return None

    def request(self, method, path, params=None, body=None, write=False):
        """Perform an allow-listed request and return the parsed JSON object."""
        kind = self.classify(method, path)
        if kind != "any" and (kind == "write") != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        url = "https://" + self.host + self.base_path + path + ("?" + urlencode(params) if params else "")
        u = urlsplit(url)
        if u.scheme != "https" or u.netloc != self.host:
            raise DisallowedRequest("host not allowed")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        hdrs = dict(self._auth(self._token()))
        hdrs.update({"Accept": "application/json", "User-Agent": "tara-tasks/0.1"})
        if data is not None:
            hdrs["Content-Type"] = "application/json"
        attempt = 0
        while True:
            log.debug("%s %s %s", self.name, method, path)     # no headers, no query, no body
            try:
                status, rh, raw = self._transport(method, url, dict(hdrs), data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # request may have been processed: never auto-retry
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._backoff(attempt))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            parsed = self._parse(raw)
            if 200 <= status < 300 and not (self._hook and self._hook(status, parsed)):
                if parsed is None or len(raw) > self.cfg.max_response_bytes:
                    raise ServerError("invalid or oversized response from " + self.name)
                return parsed
            limited = status == 429 or bool(self._hook and self._hook(status, parsed))
            msg, code = self._error_text(parsed)
            if limited:
                hint = self._wait_hint(rh)
                if hint is not None and hint > MAX_WAIT:
                    e = RateLimited("rate limited by %s; retry after about %d s" % (self.name, hint))
                    e.retry_after = hint
                    raise e
                if attempt < self.cfg.max_retries:
                    self._sleep(max(self._backoff(attempt), hint or 0.0))
                    attempt += 1
                    continue
                e = RateLimited("rate limited by %s (retries exhausted)" % self.name)
                e.retry_after = hint
                raise e
            if not write and status in (500, 502, 503, 504) and attempt < self.cfg.max_retries:
                self._sleep(self._backoff(attempt))
                attempt += 1
                continue
            raise map_error(status, code, "%s API %d: %s" % (self.name, status, msg), write)

    def _backoff(self, attempt):
        return min(MAX_WAIT, self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay)

    @staticmethod
    def _parse(raw):
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError, AttributeError):
            return None
        return out if isinstance(out, dict) else None

    def _error_text(self, parsed):
        """Return (redacted message, provider error code) from Asana or GraphQL style error bodies."""
        if not parsed:
            return "request failed", None
        errs = parsed.get("errors")
        first = errs[0] if isinstance(errs, list) and errs and isinstance(errs[0], dict) else {}
        ext = first.get("extensions") if isinstance(first.get("extensions"), dict) else {}
        msg = first.get("message") or parsed.get("message") or "request failed"
        return self._safe(msg), (ext.get("code") or first.get("code"))
