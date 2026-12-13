"""HTTP client for the Mac relay (Linux side). Allow-listed endpoints only, no redirects, bearer token from a provider,
429/Retry-After handling. Reads are retried on transient errors; a send is NEVER auto-retried when its outcome is
uncertain (network error / timeout / 5xx).

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes). Tests inject a fake."""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode

from .config import check_token
from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, IMessageError, NotFound, RateLimited,
                     ReplayError, ScriptError, ServerError, TargetNotAllowed, TransportError, WritesDisabled)
from .redact import redact

log = logging.getLogger("tara_imessage")
_READ_PATHS = (re.compile(r"^/v1/health$"), re.compile(r"^/v1/chats$"), re.compile(r"^/v1/chats/\d{1,12}/messages$"),
               re.compile(r"^/v1/search$"))
_BY_CODE = {"auth_required": AuthRequired, "access_denied": AccessDenied, "target_not_allowed": TargetNotAllowed,
            "writes_disabled": WritesDisabled, "not_found": NotFound, "bad_request": BadRequest,
            "payload_error": BadRequest, "replay": ReplayError, "rate_limited": RateLimited, "script_error": ScriptError}


def classify(method, path):
    m = str(method).upper()
    if m == "GET" and any(p.match(path) for p in _READ_PATHS):
        return "read"
    if m == "POST" and path == "/v1/send":
        return "write"
    raise DisallowedRequest("endpoint not allowed")


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Default stdlib transport. Redirects are disabled so the token never leaves the relay host."""
    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirect)   # no proxies: Tailscale only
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


class RelayClient:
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
            tok = check_token(fn())
        except AuthRequired:
            raise
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        self._secret = tok
        return tok

    def _delay(self, attempt, headers):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        try:
            d = max(d, min(float(headers.get("retry-after", 0)), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def request(self, method, path, params=None, body=None, write=False):
        kind = classify(method, path)
        if (kind == "write") != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if not self.cfg.relay_url:
            raise DisallowedRequest("relay_url is not configured")
        url = self.cfg.relay_url + path + ("?" + urlencode(params) if params else "")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        hdrs = {"Authorization": "Bearer " + self._token(), "Accept": "application/json",
                "User-Agent": "tara-imessage/0.1"}
        if data is not None:
            hdrs["Content-Type"] = "application/json"
        attempt = 0
        while True:
            try:
                status, rh, raw = self._transport(method, url, dict(hdrs), data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # the request may have reached the relay: never auto-retry
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return self._json(raw)
            etype, msg, uncertain = self._parse_error(raw)
            limited = status == 429
            retry = limited or (not write and status in (500, 502, 503, 504))
            if retry and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            raise self._error(status, etype, msg, write, uncertain)

    def _error(self, status, etype, msg, write, uncertain):
        text = "relay %d: %s" % (status, msg)
        cls = _BY_CODE.get(etype)
        if cls is None:
            cls = ServerError if status >= 500 else (RateLimited if status == 429 else IMessageError)
        e = cls(text)
        e.uncertain = bool(write and status != 429 and (uncertain or (status >= 500 and cls not in _BY_CODE.values())))
        return e

    def _json(self, raw):
        if len(raw) > self.cfg.max_response_bytes:
            raise BadRequest("response too large")
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise ServerError("relay returned invalid JSON") from None
        if not isinstance(out, dict):
            raise ServerError("relay returned unexpected JSON")
        return out

    def _parse_error(self, raw):
        try:
            err = json.loads(raw.decode("utf-8", "replace")).get("error") or {}
            msg = redact(str(err.get("message") or "request failed"), [self._secret] if self._secret else ())[:300]
            return err.get("type"), msg, err.get("uncertain") is True
        except (ValueError, AttributeError, TypeError):
            return None, "request failed", False
