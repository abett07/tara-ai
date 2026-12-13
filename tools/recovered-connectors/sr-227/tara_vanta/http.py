"""Allow-listed Vanta REST API HTTP layer (stdlib urllib, injectable transport).

transport(method, url, headers, timeout, max_bytes, body=None) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes of the response body (callers detect truncation).

Rules enforced for EVERY request, before a token is even requested:
  * https://api.vanta.com/v1 only, no redirects; method + path shape + query-parameter names must match
    scopes.ENDPOINTS (ASSUMED table, see scopes.py);
  * the endpoint's OAuth scope must be in config.granted_scopes;
  * side-effecting endpoints are only reachable through post()/post_multipart() and need config.writes_enabled.
Retries: reads retry 408/429/500/502/503/504/transport errors; honour Retry-After (seconds or HTTP-date) up to
config.max_retry_after, longer waits are returned to the caller as RateLimited(retry_after=...).
Writes retry ONLY on 429 (the request was not executed). Any other uncertain write failure is marked outcome-unknown.
401 triggers one token refresh (the request was not executed, so this is safe for writes too).
"""
import datetime
import email.utils
import inspect
import json
import logging
import random
import secrets
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qsl, quote, unquote, urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, Conflict, DisallowedRequest, InvalidResponse, NotFound,
                     RateLimited, ResponseTooLarge, ScopeMissing, ServerError, TransportError, VantaError,
                     WritesDisabled)
from .redact import redact
from .scopes import API_HOST, ENDPOINTS, PREFIX, norm_scope

log = logging.getLogger("tara_vanta")
READ_RETRY = {408, 429, 500, 502, 503, 504}
WRITE_RETRY = {429}
MAX_LINK_CHARS = 4096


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
    if u.scheme != "https" or u.netloc != API_HOST or u.fragment or u.username or u.password or port:
        raise DisallowedRequest("host not allowed")
    path = unquote(u.path)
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


def url_for(path, params=None):
    url = "https://" + API_HOST + PREFIX + quote(path, safe=":@/._-")
    if params:
        url += "?" + urlencode(params, quote_via=quote)
    return url


def urllib_transport(method, url, headers, timeout, max_bytes, body=None):
    """Default stdlib transport. Redirects are disabled so credentials can never be sent to another host."""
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


def build_multipart(filename, content, content_type):
    """One file part named 'file'. Returns (body_bytes, header_value). filename must already be a safe name."""
    boundary = "tara" + secrets.token_hex(16)
    b = boundary.encode("ascii")
    if b in content:
        raise InvalidResponse("could not build a multipart body")
    head = ('--%s\r\nContent-Disposition: form-data; name="file"; filename="%s"\r\nContent-Type: %s\r\n\r\n'
            % (boundary, filename, content_type)).encode("ascii")
    return head + content + ("\r\n--%s--\r\n" % boundary).encode("ascii"), "multipart/form-data; boundary=" + boundary


def _accepts_refresh(fn):
    try:
        ps = inspect.signature(fn).parameters
    except (TypeError, ValueError):
        return False
    return "refresh" in ps or any(p.kind == p.VAR_KEYWORD for p in ps.values())


class VantaHTTP:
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
            raise ScopeMissing("OAuth grant lacks a scope for %s; needs one of: %s" % (endpoint_name, ", ".join(ep.scopes)))
        return ep

    def _token(self, refresh):
        if not callable(self._fn):
            raise AuthRequired("no token provider configured")
        try:
            tok = self._fn(refresh=True) if refresh and _accepts_refresh(self._fn) else self._fn()
        except VantaError as e:
            raise AuthRequired(redact(str(e))) from None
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
            if dt.tzinfo is None:
                dt = dt.replace(tzinfo=datetime.timezone.utc)
            return max(0.0, dt.timestamp() - self._clock())
        except (TypeError, ValueError, IndexError, OverflowError):
            return None

    def _delay(self, attempt, ra):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        return d if ra is None else max(d, ra)

    # ---- public ----
    def get(self, path, params=None, max_bytes=None):
        return self._request("GET", url_for(path, params), None, None, False, max_bytes)

    def post(self, path, body):
        """Only called by the apply layer after the approval gate."""
        return self._request("POST", url_for(path), json.dumps(body).encode("utf-8"), "application/json; charset=utf-8", True, None)

    def post_multipart(self, path, filename, content, content_type):
        """Only called by the apply layer after the approval gate. Uploads one file."""
        data, ctype = build_multipart(filename, content, content_type)
        return self._request("POST", url_for(path), data, ctype, True, None)

    def _request(self, method, url, payload, ctype, write, max_bytes):
        ep, _groups = match_endpoint(method, url)
        if ep.side_effect != write:
            raise DisallowedRequest("endpoint access class mismatch")
        if write and self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled")
        self.check_scope(ep.name)
        cap = min(max_bytes or self.cfg.max_response_bytes, 24 * 1024 * 1024)
        retry_on = WRITE_RETRY if write else READ_RETRY
        token, refreshed, attempt = self._token(False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": "tara-vanta/0.1"}
            if payload is not None:
                hdrs["Content-Type"] = ctype
            log.debug("vanta %s %s", method, ep.name)   # endpoint name only: no URL, headers or body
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
                    raise AuthRequired("Vanta rejected the access token (401) after refresh")
                token, refreshed = self._token(True), True
                continue
            msg, code = self._parse_error(rb)
            ra = self._retry_after(rh)
            if status in retry_on:
                too_long = ra is not None and ra > self.cfg.max_retry_after
                if attempt >= self.cfg.max_retries or too_long:
                    cls = RateLimited if status == 429 else ServerError
                    err = cls("Vanta %d after %d retries: %s" % (status, attempt, msg))
                    err.uncertain = bool(write and cls is ServerError)
                    err.retry_after = ra
                    raise err
                self._sleep(self._delay(attempt, ra))
                attempt += 1
                continue
            err = self._map(status, msg, code, write)
            err.retry_after = ra
            raise err

    def _map(self, status, msg, code, write):
        text = "Vanta %d%s: %s" % (status, " " + code if code else "", msg)
        if status == 403:
            return AccessDenied(text + " (missing OAuth scope, plan feature or API app access: see README)")
        table = {400: BadRequest, 404: NotFound, 409: Conflict, 410: NotFound, 413: BadRequest, 422: BadRequest}
        if status in table:
            return table[status](text)
        if status == 429:
            return RateLimited(text)
        if status >= 500 or status == 408:
            err = ServerError(text)
            err.uncertain = bool(write)
            return err
        return VantaError(text)

    def _ok(self, body, cap):
        if len(body) > cap:
            raise ResponseTooLarge("Vanta response exceeds the %d byte cap" % cap)
        if not body.strip():
            return {}
        try:
            obj = json.loads(body.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise InvalidResponse("Vanta returned invalid JSON") from None
        if not isinstance(obj, dict):
            raise InvalidResponse("Vanta returned an unexpected response")
        return obj

    def _parse_error(self, body):
        """ASSUMED error body shape: {"error": "..."} or {"message": "...", "code": "..."}; unknown shapes give a generic text."""
        try:
            obj = json.loads(body.decode("utf-8", "replace"))
            err = obj.get("error", obj) if isinstance(obj, dict) else {}
            if isinstance(err, str):
                return self._safe(err), None
            code = err.get("code") if isinstance(err.get("code"), str) and len(err.get("code")) <= 64 else None
            return self._safe(err.get("message") or "request failed"), code
        except (ValueError, AttributeError, TypeError):
            return "request failed", None
