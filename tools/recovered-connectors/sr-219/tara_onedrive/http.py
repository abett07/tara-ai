"""Allow-listed Microsoft Graph v1.0 HTTP layer (stdlib urllib, injectable transport).

transport(method, url, headers, timeout, max_bytes, body=None) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes of the response body (callers detect truncation) and must NOT follow redirects.

Rules enforced for EVERY request, before a token is even requested:
  * https://graph.microsoft.com/v1.0 only; method + path shape + query-parameter names (+ values where pinned) must
    match scopes.ENDPOINTS; the endpoint's documented delegated scopes must intersect config.granted_scopes;
  * side-effecting endpoints are only reachable through put_bytes/post_json/patch_json/delete and need writes_enabled.
@odata.nextLink URLs are followed only if they match the SAME endpoint and the SAME path ids as the first request.
Downloads: GET .../content answers 302 with a pre-authenticated URL. That URL is fetched with NO Authorization header,
only over https, only on config.download_host_suffixes, no redirects, size-capped.
Throttling: reads retry 408/429/500/502/503/504/509/transport errors; Retry-After (seconds or HTTP-date) is honoured up to
config.max_retry_after, longer waits are returned to the caller as RateLimited(retry_after=...).
Writes retry ONLY on 429 (Graph did not execute it). Any other uncertain write failure is marked outcome-unknown.
401 triggers one token refresh (the request was not executed, so this is safe for writes too).
"""
import email.utils
import inspect
import json
import logging
import random
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qsl, quote, unquote, urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, Conflict, DisallowedRequest, DownloadRefused,
                     InvalidResponse, NotFound, OneDriveError, RateLimited, ResponseTooLarge, ResyncRequired,
                     ScopeMissing, ServerError, TransportError, WritesDisabled)
from .redact import redact
from .scopes import ENDPOINTS, GRAPH_HOST, PREFIX, norm_scope

log = logging.getLogger("tara_onedrive")
READ_RETRY = {408, 429, 500, 502, 503, 504, 509}
WRITE_RETRY = {429}
MAX_LINK_CHARS = 8192
REDIRECTS = {301, 302, 303, 307, 308}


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
    path = unquote(u.path)
    if "%" in path or any(s in (".", "..") for s in path.split("/")) or "\x00" in path:
        raise DisallowedRequest("endpoint not allowed")
    wrong_method = False
    for ep in ENDPOINTS.values():
        m = ep.pattern.match(path)
        if not m:
            continue
        if ep.method != method:
            wrong_method = True     # keep looking: GET .../children vs POST .../children
            continue
        seen = {}
        for k, v in parse_qsl(u.query, keep_blank_values=True):
            if k not in ep.params:
                raise DisallowedRequest("query parameter not allowed")
            seen[k] = seen.get(k, 0) + 1
            if seen[k] > 1:
                raise DisallowedRequest("query parameter repeated")
            if k in ep.values and v not in ep.values[k]:
                raise DisallowedRequest("query parameter value not allowed")
        return ep, m.groups()
    raise DisallowedRequest("method not allowed for this endpoint" if wrong_method else "endpoint not allowed")


def _q(s, safe="", encoding=None, errors=None):
    return quote(s, safe="$:',@", encoding=encoding, errors=errors)


def url_for(path, params=None):
    url = "https://" + GRAPH_HOST + PREFIX + quote(path, safe=":@/._-!,()'=")
    if params:
        url += "?" + urlencode(params, quote_via=_q)
    return url


def urllib_transport(method, url, headers, timeout, max_bytes, body=None):
    """Default stdlib transport. Redirects are disabled so the token can never be sent to another host."""
    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(_NoRedirect)
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        resp = opener.open(req, timeout=timeout)
    except urllib.error.HTTPError as e:     # includes 3xx, because redirects are refused above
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


def check_download_url(url, suffixes):
    """Pre-authenticated download URL: https, no userinfo/port, host equals or ends with an allowed suffix."""
    if not isinstance(url, str) or len(url) > MAX_LINK_CHARS:
        raise DownloadRefused("download URL refused")
    u = urlsplit(url)
    try:
        port = u.port
    except ValueError:
        raise DownloadRefused("download URL refused") from None
    host = (u.hostname or "").lower()
    ok = any(host == s or host.endswith("." + s) for s in suffixes)
    if u.scheme != "https" or not ok or u.username or u.password or port or u.fragment:
        raise DownloadRefused("download host is not on the allow-list")
    return url


class GraphHTTP:
    def __init__(self, config, transport=None, sleep=time.sleep, rand=random.random, clock=time.time):
        self.cfg = config
        prov = config.token_provider
        self._fn = getattr(prov, "get_token", None) or prov
        self._transport = transport or urllib_transport
        self._sleep, self._rand, self._clock = sleep, rand, clock
        self._secret = None
        self.last_endpoint = None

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
        except OneDriveError as e:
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
            return max(0.0, email.utils.parsedate_to_datetime(str(v)).timestamp() - self._clock())
        except (TypeError, ValueError, IndexError, OverflowError):
            return None

    def _delay(self, attempt, ra):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        return d if ra is None else max(d, ra)

    # ---- public reads ----
    def expected(self, path):
        """(endpoint name, path ids) for a path; used to pin @odata.nextLink to the original request."""
        ep, groups = match_endpoint("GET", url_for(path))
        return ep.name, groups

    def get(self, path, params=None):
        return self._request("GET", url_for(path, params))

    def get_next(self, link, expect):
        return self._request("GET", link, expect=expect)

    def get_download(self, path):
        """GET .../content -> ('redirect', url) or ('inline', bytes). Never follows the redirect itself."""
        r = self._request("GET", url_for(path), maxb=self.cfg.max_download_bytes)
        if "__redirect__" in r:
            return "redirect", r["__redirect__"]
        return "inline", r["__bytes__"]

    def fetch_download_url(self, url):
        """Fetch a pre-authenticated download URL. NO Authorization header is ever sent to it."""
        check_download_url(url, self.cfg.download_host_suffixes)
        cap, attempt = self.cfg.max_download_bytes, 0
        while True:
            try:
                status, rh, rb = self._transport("GET", url, {"User-Agent": "tara-onedrive/0.1"}, self.cfg.timeout, cap, None)
            except TransportError:
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, None))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if status == 200:
                if len(rb) > cap:
                    raise DownloadRefused("file exceeds the %d byte download cap" % cap)
                return rb
            if status in READ_RETRY:
                ra = self._retry_after(rh)
                if attempt >= self.cfg.max_retries or (ra is not None and ra > self.cfg.max_retry_after):
                    err = RateLimited("download throttled") if status in (429, 509) else ServerError("download failed %d" % status)
                    err.retry_after = ra
                    raise err
                self._sleep(self._delay(attempt, ra))
                attempt += 1
                continue
            if status in REDIRECTS:
                raise DisallowedRequest("download URL redirected; redirects are refused")
            raise self._map(status, "download failed", None, False, "download")

    # ---- public writes (tools call these only after the approval gate) ----
    def put_bytes(self, path, params, data):
        return self._request("PUT", url_for(path, params), data, True, None, {"Content-Type": "application/octet-stream"})

    def post_json(self, path, obj):
        return self._request("POST", url_for(path), json.dumps(obj).encode("utf-8"), True, None,
                             {"Content-Type": "application/json; charset=utf-8"})

    def patch_json(self, path, obj, if_match=None):
        h = {"Content-Type": "application/json; charset=utf-8"}
        if if_match:
            h["If-Match"] = if_match
        return self._request("PATCH", url_for(path), json.dumps(obj).encode("utf-8"), True, None, h)

    def delete(self, path, if_match=None):
        return self._request("DELETE", url_for(path), None, True, None, {"If-Match": if_match} if if_match else None)

    def _request(self, method, url, body=None, write=False, expect=None, extra=None, maxb=None):
        ep, groups = match_endpoint(method, url)
        if expect is not None and (ep.name, groups) != tuple(expect):
            raise DisallowedRequest("page link does not match the original request")
        if ep.side_effect != write:
            raise DisallowedRequest("endpoint access class mismatch")
        if write and self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled")
        self.check_scope(ep.name)
        self.last_endpoint = ep.name
        retry_on = WRITE_RETRY if write else READ_RETRY
        cap = maxb or self.cfg.max_response_bytes
        token, refreshed, attempt = self._token(False), False, 0
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": "tara-onedrive/0.1"}
            hdrs.update(extra or {})
            log.debug("graph %s %s", method, ep.name)   # endpoint name only: no URL, headers or body
            try:
                status, rh, rb = self._transport(method, url, hdrs, self.cfg.timeout, cap, body)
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
                return self._ok(ep, rb, cap)
            if status in REDIRECTS and ep.redirect:
                loc = rh.get("location")
                if not isinstance(loc, str) or not loc:
                    raise InvalidResponse("redirect without a location")
                return {"__redirect__": loc}
            if status in REDIRECTS:
                raise DisallowedRequest("unexpected redirect; redirects are refused")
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
                    cls = RateLimited if status in (429, 509) else ServerError
                    err = cls("Graph %d after %d retries: %s" % (status, attempt, msg))
                    err.uncertain = bool(write and cls is ServerError)
                    err.request_id, err.retry_after = rid, ra
                    raise err
                self._sleep(self._delay(attempt, ra))
                attempt += 1
                continue
            err = self._map(status, msg, code, write, ep.name)
            err.request_id, err.retry_after = rid, ra
            raise err

    def _map(self, status, msg, code, write, ep_name):
        text = "Graph %d%s: %s" % (status, " " + code if code else "", msg)
        if status == 410 and ep_name == "delta":
            return ResyncRequired(text + " (delta token no longer valid; local delta state was reset)")
        if status == 403:
            return AccessDenied(text + " (missing consent, admin consent, sharing policy, licence or permission: see README)")
        if status in (429, 509) or code in ("TooManyRequests", "activityLimitReached", "throttledRequest"):
            err = RateLimited(text)
            err.uncertain = bool(write and status == 509)
            return err
        table = {400: BadRequest, 404: NotFound, 409: Conflict, 410: NotFound, 412: Conflict, 413: BadRequest,
                 415: BadRequest, 416: BadRequest, 422: BadRequest, 423: Conflict}
        if status in table:
            return table[status](text)
        if status >= 500 or status == 408:
            err = ServerError(text)
            err.uncertain = bool(write)
            return err
        return OneDriveError(text)

    def _ok(self, ep, body, cap):
        if len(body) > cap:
            if ep.redirect:
                raise DownloadRefused("file exceeds the %d byte download cap" % cap)
            raise ResponseTooLarge("Graph response exceeds the %d byte cap" % cap)
        if ep.redirect:                                  # 200 with the content inline instead of a 302
            return {"__bytes__": body}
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
