"""Allow-listed, GET-only HTTP layer for the Slack Web API with Retry-After handling and ok:false mapping.

transport signature: transport(method, url, headers, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes of body. The token only ever travels in the Authorization header.
"""
import inspect
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode

from .allowlist import API_BASE, analyze_scopes, check_request
from .errors import (RETRYABLE, AccessDenied, AuthRequired, NotFound, RateLimited, ServerError,
                     SlackError, TransportError, UnsafeToken, clean_code, make_error)
from .redact import redact

log = logging.getLogger("tara_slack")
JSON_CAP = 5 * 1024 * 1024
_SCOPE_RE = re.compile(r"^[A-Za-z0-9_.:\-]{1,80}$")
_BAD_TOKEN = re.compile(r"[\s\x00-\x1f\x7f]")


def urllib_transport(method, url, headers, timeout, max_bytes):
    """Default stdlib transport. Redirects are disabled (never follows to another host)."""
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


def parse_retry_after(value):
    try:
        v = float(value)
    except (TypeError, ValueError):
        return None
    return v if v >= 0 else None


def _clean_params(params):
    out = {}
    for k, v in (params or {}).items():
        if v is None:
            continue
        out[k] = ("true" if v else "false") if isinstance(v, bool) else str(v)
    return out


class SlackHTTP:
    def __init__(self, token_provider, transport=None, sleep=time.sleep, max_retries=3, base_delay=0.5,
                 max_retry_after=120.0, rand=random.random, timeout=30, forbid_write_scopes=False):
        self._fn = getattr(token_provider, "get_token", None) or token_provider
        if not callable(self._fn):
            raise TypeError("token_provider must be callable or have get_token()")
        self._transport = transport or urllib_transport
        self._sleep, self.max_retries, self.base_delay = sleep, max_retries, base_delay
        self.max_retry_after, self._rand, self.timeout = max_retry_after, rand, timeout
        self.forbid_write_scopes = forbid_write_scopes
        self.last_scopes = None      # from the x-oauth-scopes response header, when Slack sends it
        self._secret = None

    def _token(self, refresh):
        try:
            tok = self._fn(refresh=True) if refresh and _accepts_refresh(self._fn) else self._fn()
        except SlackError:
            raise                      # our own providers (config.py) use safe messages
        except Exception as e:         # message may contain secrets: report type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        tok = tok.strip()
        if _BAD_TOKEN.search(tok) or len(tok) > 512:
            raise AuthRequired("token has an invalid format")
        if tok.startswith("xapp-"):
            raise AuthRequired("app-level (xapp-) tokens are not supported; use a bot or user token")
        self._secret = tok
        return tok

    def _backoff(self, attempt, retry_after):
        jitter = self._rand() * self.base_delay
        if retry_after is not None:
            return retry_after + jitter
        return self.base_delay * (2 ** attempt) + jitter

    def _pause(self, attempt, retry_after, cls, what):
        """Sleep before a retry, or raise when retries are exhausted / Retry-After is above the cap."""
        if retry_after is not None and retry_after > self.max_retry_after:
            raise RateLimited("Slack asked to wait %ds (above the %ds cap); try again later"
                              % (retry_after, self.max_retry_after), retry_after=retry_after)
        if attempt >= self.max_retries:
            raise cls("%s after %d retries" % (what, attempt), retry_after=retry_after)
        self._sleep(self._backoff(attempt, retry_after))

    def _note_scopes(self, headers):
        raw = headers.get("x-oauth-scopes")
        if raw is None:
            return
        self.last_scopes = sorted(s for s in (x.strip() for x in str(raw).split(",")) if _SCOPE_RE.match(s))
        if self.forbid_write_scopes:
            bad = analyze_scopes(self.last_scopes)["write_scopes"]
            if bad:
                raise UnsafeToken("token has write-capable scopes (%s); use a read-only token" % ", ".join(bad[:5]))

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def call(self, method, params=None):
        """GET https://slack.com/api/<method>; returns the parsed JSON dict when ok is true."""
        qs = _clean_params(params)
        url = API_BASE + "/api/" + method + ("?" + urlencode(qs) if qs else "")
        check_request("GET", url)
        token, refreshed, attempt = self._token(False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json",
                    "User-Agent": "tara-slack-ro/0.1"}
            log.debug("slack GET %s", method)      # method name only: no headers, no query, nothing secret
            try:
                status, rh, body = self._transport("GET", url, hdrs, self.timeout, JSON_CAP)
            except TransportError:
                if attempt >= self.max_retries:
                    raise
                self._sleep(self._backoff(attempt, None))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if len(body) > JSON_CAP:
                raise SlackError("Slack response too large")
            retry_after = parse_retry_after(rh.get("retry-after"))
            if status == 429 or status >= 500:
                self._pause(attempt, retry_after, RateLimited if status == 429 else ServerError,
                            "Slack HTTP %d" % status)
                attempt += 1
                continue
            self._note_scopes(rh)
            try:
                data = json.loads(body.decode("utf-8"))
            except (ValueError, UnicodeDecodeError):
                data = None
            if not isinstance(data, dict):
                text = "Slack returned HTTP %d without valid JSON" % status
                raise {401: AuthRequired, 403: AccessDenied, 404: NotFound}.get(status, SlackError)(text)
            if data.get("ok") is True and 200 <= status < 300:
                return data
            err = clean_code(data.get("error"))
            if err in RETRYABLE:
                self._pause(attempt, retry_after, RateLimited if err in ("ratelimited", "rate_limited") else ServerError,
                            "Slack error '%s'" % err)
                attempt += 1
                continue
            if err == "token_expired" and not refreshed and _accepts_refresh(self._fn):
                token, refreshed = self._token(True), True
                continue
            raise make_error(err, data, retry_after)
