"""Allow-listed Microsoft Graph v1.0 HTTP layer (stdlib urllib, injectable transport).

transport(method, url, headers, timeout, max_bytes, body=None) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes of the response body (callers detect truncation).

Rules enforced for EVERY request, before a token is even requested:
  * https://graph.microsoft.com/v1.0 only; method + path shape + query-parameter names must match scopes.ENDPOINTS
    (OData key form /mailFolders('id') in server-built links is normalised to /mailFolders/id first);
  * the endpoint's documented delegated scopes must intersect config.granted_scopes;
  * side-effecting endpoints are only reachable through post()/patch() and need config.writes_enabled; endpoints
    that notify other people also need config.sending_enabled.
@odata.nextLink / deltaLink URLs are followed only if they match the SAME endpoint and the SAME path ids as the
first request. Only three Prefer values can ever be sent (outlook.timezone, outlook.body-content-type,
odata.maxpagesize), each validated.
Retries: reads retry 408/429/500/502/503/504/transport errors; honour Retry-After (seconds or HTTP-date) up to
config.max_retry_after, longer waits are returned to the caller as RateLimited(retry_after=...).
Writes retry ONLY on 429 (Graph did not execute it). Any other uncertain write failure is marked outcome-unknown.
401 triggers one token refresh (the request was not executed, so this is safe for writes too).
"""
import datetime
import email.utils
import inspect
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qsl, quote, unquote, urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, Conflict, DeltaResetRequired, DisallowedRequest,
                     InvalidResponse, NotFound, OutlookError, RateLimited, ResponseTooLarge, ScopeMissing,
                     ServerError, TransportError, WritesDisabled)
from .redact import redact
from .scopes import ENDPOINTS, GRAPH_HOST, PREFIX, norm_scope
from .tz import resolve_tz

log = logging.getLogger("tara_outlook")
READ_RETRY = {408, 429, 500, 502, 503, 504}
WRITE_RETRY = {429}
MAX_LINK_CHARS = 4096
_KEYFORM = re.compile(r"\('([A-Za-z0-9_\-=.]{1,512})'\)")
_DELTA_GONE = ("SyncStateNotFound", "syncStateNotFound", "ResyncRequired", "resyncRequired", "SyncStateInvalid")


def match_endpoint(method, url):
    """Return (Endpoint, path_groups). Raise DisallowedRequest unless the request is allow-listed."""
    method = str(method).upper()
    if not isinstance(url, str) or len(url) > MAX_LINK_CHARS:
        raise DisallowedRequest("endpoint not allowed")
    u = urlsplit(url)
    try:
        port = u.port
    except ValueError:
        raise DisallowedRequest("host not allowed") from None
    if u.scheme != "https" or u.netloc != GRAPH_HOST or u.fragment or u.username or u.password or port:
        raise DisallowedRequest("host not allowed")
    path = _KEYFORM.sub(r"/\1", unquote(u.path))
    if "%" in path or any(s in (".", "..") for s in path.split("/")):
        raise DisallowedRequest("endpoint not allowed")
    wrong_method = False
    for ep in ENDPOINTS.values():
        m = ep.pattern.match(path)
        if not m:
            continue
        if ep.method != method:
            wrong_method = True
            continue
        seen = {}
        for k, _v in parse_qsl(u.query, keep_blank_values=True):
            if k not in ep.params:
                raise DisallowedRequest("query parameter not allowed")
            seen[k] = seen.get(k, 0) + 1
            if seen[k] > 1:
                raise DisallowedRequest("query parameter repeated")
        return ep, m.groups()
    raise DisallowedRequest("method not allowed for this endpoint" if wrong_method else "endpoint not allowed")


def _q(s, safe="", encoding=None, errors=None):
    return quote(s, safe="$:',", encoding=encoding, errors=errors)


def url_for(path, params=None):
    url = "https://" + GRAPH_HOST + PREFIX + quote(path, safe=":@/._-")
    if params:
        url += "?" + urlencode(params, quote_via=_q)
    return url


def build_prefer(prefer):
    """dict -> Prefer header value. Only the three documented keys, each validated."""
    if not prefer:
        return None
    parts = []
    for k, v in prefer.items():
        if k == "outlook.timezone":
            parts.append('outlook.timezone="%s"' % resolve_tz(v)[1])
        elif k == "outlook.body-content-type" and v in ("text", "html"):
            parts.append('outlook.body-content-type="%s"' % v)
        elif k == "odata.maxpagesize" and isinstance(v, int) and not isinstance(v, bool) and 1 <= v <= 200:
            parts.append("odata.maxpagesize=%d" % v)
        else:
            raise DisallowedRequest("Prefer value not allowed")
    return ", ".join(parts)


def urllib_transport(method, url, headers, timeout, max_bytes, body=None):
    """Default stdlib transport. Redirects are disabled so the token can never be sent to another host."""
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


class GraphHTTP:
    def __init__(self, config, transport=None, sleep=time.sleep, rand=random.random, clock=time.time):
        self.cfg = config
        prov = config.token_provider
        self._fn = getattr(prov, "get_token", None) or prov
        self._transport = transport or urllib_transport
        self._sleep, self._rand, self._clock = sleep, rand, clock
        self._secret = None

    # ---- guards ----
    def check_scope(self, endpoint_name):
        ep = ENDPOINTS[endpoint_name]
        if not ({norm_scope(s) for s in ep.scopes} & self.cfg.granted_scopes):
            raise ScopeMissing("delegated grant lacks a permission for %s; needs one of: %s" % (
                endpoint_name, ", ".join(ep.scopes[:3])))
        return ep

    def _token(self, refresh):
        if not callable(self._fn):
            raise AuthRequired("no token provider configured")
        try:
            tok = self._fn(refresh=True) if refresh and _accepts_refresh(self._fn) else self._fn()
        except OutlookError as e:
            raise AuthRequired(str(e)) from None
        except Exception as e:  # provider messages may contain secrets: type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        self._secret = tok
        return tok

    def _safe(self, text, n=300):
        return redact(text, [self._secret] if self._secret else ())[:n]

    def _retry_after(self, headers):
        v = headers.get("retry-after")
        if v is None:
            return None
        try:
            return max(0.0, float(v))
        except (TypeError, ValueError):
            pass
        try:
            dt = email.utils.parsedate_to_datetime(str(v))
            if dt.tzinfo is None:       # '-0000' style dates parse as naive: they mean UTC
                dt = dt.replace(tzinfo=datetime.timezone.utc)
            return max(0.0, dt.timestamp() - self._clock())
        except (TypeError, ValueError, IndexError, OverflowError):
            return None

    def _delay(self, attempt, ra):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        return d if ra is None else max(d, ra)

    # ---- public ----
    def expected(self, path, loose=False):
        """(endpoint name, path ids) for a GET path; used to pin @odata.nextLink / deltaLink to the original request.
        loose=True pins only the endpoint (folder links may carry the real folder id instead of 'inbox')."""
        ep, groups = match_endpoint("GET", url_for(path))
        return (ep.name, None) if loose else (ep.name, groups)

    def get(self, path, params=None, prefer=None, max_bytes=None):
        return self._request("GET", url_for(path, params), None, False, None, prefer, max_bytes)

    def get_next(self, link, expect, prefer=None, max_bytes=None):
        return self._request("GET", link, None, False, expect, prefer, max_bytes)

    def post_read(self, path, body, prefer=None):
        """POST that only reads (getSchedule). The endpoint table decides: side_effect must be False."""
        return self._request("POST", url_for(path), body, False, None, prefer, None)

    def post(self, path, body):
        """Only called by the apply layer after the approval gate."""
        return self._request("POST", url_for(path), body, True, None, None, None)

    def patch(self, path, body):
        return self._request("PATCH", url_for(path), body, True, None, None, None)

    def _request(self, method, url, body, write, expect, prefer, max_bytes):
        ep, groups = match_endpoint(method, url)
        if expect is not None and (ep.name != expect[0] or (expect[1] is not None and groups != tuple(expect[1]))):
            raise DisallowedRequest("page link does not match the original request")
        if ep.side_effect != write:
            raise DisallowedRequest("endpoint access class mismatch")
        if write and self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled")
        self.check_scope(ep.name)
        prefer_hdr = build_prefer(prefer)
        cap = min(max_bytes or self.cfg.max_response_bytes, 24 * 1024 * 1024)
        payload = None if body is None else json.dumps(body).encode("utf-8")
        retry_on = WRITE_RETRY if write else READ_RETRY
        token, refreshed, attempt = self._token(False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": "tara-outlook/0.1"}
            if prefer_hdr:
                hdrs["Prefer"] = prefer_hdr
            if payload is not None:
                hdrs["Content-Type"] = "application/json; charset=utf-8"
            log.debug("graph %s %s", method, ep.name)   # endpoint name only: no URL, headers or body
            try:
                status, rh, rb = self._transport(method, url, hdrs, self.cfg.timeout, cap, payload)
            except TransportError:
                if write:
                    err = TransportError("network error during write; outcome unknown")
                    err.uncertain = True
                    raise err from None
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, None))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return self._ok(rb, cap)
            if status == 401:
                if refreshed:
                    raise AuthRequired("Graph rejected the access token (401) after refresh")
                token, refreshed = self._token(True), True
                continue
            msg, code, rid = self._parse_error(rb)
            ra = self._retry_after(rh)
            if status in retry_on:
                too_long = ra is not None and ra > self.cfg.max_retry_after
                if attempt >= self.cfg.max_retries or too_long:
                    cls = RateLimited if status == 429 else ServerError
                    err = cls("Graph %d after %d retries: %s" % (status, attempt, msg))
                    err.uncertain = bool(write and cls is ServerError)
                    err.request_id, err.retry_after = rid, ra
                    raise err
                self._sleep(self._delay(attempt, ra))
                attempt += 1
                continue
            err = self._map(status, msg, code, write)
            err.request_id, err.retry_after = rid, ra
            raise err

    def _map(self, status, msg, code, write):
        text = "Graph %d%s: %s" % (status, " " + code if code else "", msg)
        if code in _DELTA_GONE or (status == 410 and "delta" in (msg or "").lower()):
            return DeltaResetRequired(text + " (discard the stored delta link and run a full sync)")
        if status == 403:
            return AccessDenied(text + " (missing consent, admin consent, licence or mailbox access: see README)")
        if code in ("TooManyRequests", "ApplicationThrottled", "MailboxConcurrency", "activityLimitReached"):
            return RateLimited(text)
        table = {400: BadRequest, 404: NotFound, 409: Conflict, 410: NotFound, 413: BadRequest, 422: BadRequest,
                 423: Conflict}
        if status in table:
            return table[status](text)
        if status >= 500 or status == 408:
            err = ServerError(text)
            err.uncertain = bool(write)
            return err
        return OutlookError(text)

    def _ok(self, body, cap):
        if len(body) > cap:
            raise ResponseTooLarge("Graph response exceeds the %d byte cap" % cap)
        if not body.strip():
            return {}
        try:
            obj = json.loads(body.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise InvalidResponse("Graph returned invalid JSON") from None
        if not isinstance(obj, dict):
            raise InvalidResponse("Graph returned an unexpected response")
        return obj

    def _parse_error(self, body):
        """Graph error body: {"error": {"code", "message", "innerError": {"request-id", ...}}}."""
        try:
            err = json.loads(body.decode("utf-8", "replace")).get("error", {})
            if isinstance(err, str):
                return self._safe(err), None, None
            inner = err.get("innerError") if isinstance(err.get("innerError"), dict) else {}
            rid = inner.get("request-id")
            rid = rid if isinstance(rid, str) and len(rid) <= 64 else None
            code = err.get("code")
            code = code if isinstance(code, str) and len(code) <= 64 else None
            return self._safe(err.get("message") or "request failed"), code, rid
        except (ValueError, AttributeError, TypeError):
            return "request failed", None, None
