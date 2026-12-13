"""Salesforce REST adapter transport: allow-listed endpoints only, 401 refresh-once, 429/503 Retry-After, and
daily API limit tracking from the Sforce-Limit-Info header.

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes); tests inject a fake.
ASSUMPTION (unverified live): paths, header names and error shapes follow Salesforce's documented REST API.
"""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from urllib.parse import urlencode, urlsplit

from .errors import (AccessDenied, ApiLimitReached, AuthRequired, BadRequest, Conflict, DisallowedRequest, NotFound,
                     RateLimited, ServerError, TransportError)
from .redact import redact

log = logging.getLogger("tara_salesforce")

_T = r"(Account|Contact|Lead|Opportunity|Task)"
_ID = r"[A-Za-z0-9]{15}(?:[A-Za-z0-9]{3})?"
_LOCATOR = r"01g[A-Za-z0-9]{12,15}-\d{1,7}"
_USAGE = re.compile(r"api-usage=(\d{1,12})/(\d{1,12})")


def endpoints(version, allow_delete=False):
    """(method, path regex, kind). Everything else is refused: no queryAll, composite, batch, Bulk API,
    metadata, tooling, apex, merge, undelete. DELETE exists only for ONE record and only when allow_delete."""
    b = r"^/services/data/v" + re.escape(version)
    out = [
        ("GET", re.compile(b + "/query$"), "read"),
        ("GET", re.compile(b + "/query/" + _LOCATOR + "$"), "read"),
        ("GET", re.compile(b + "/search$"), "read"),
        ("GET", re.compile(b + "/limits$"), "read"),
        ("POST", re.compile(b + "/sobjects/" + _T + "$"), "write"),
        ("PATCH", re.compile(b + "/sobjects/" + _T + "/" + _ID + "$"), "write"),
    ]
    if allow_delete:
        out.append(("DELETE", re.compile(b + "/sobjects/" + _T + "/" + _ID + "$"), "delete"))
    return out


def classify(method, path, version="60.0", allow_delete=False):
    """Return 'read', 'write' or 'delete' for an allow-listed request, else raise DisallowedRequest."""
    for m, pat, kind in endpoints(version, allow_delete):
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


_DAYS = ("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
_MONTHS = ("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
_ISO = re.compile(r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.\d+)?(?:Z|\+0000|\+00:00)$")


def http_date(iso):
    """Salesforce LastModifiedDate (UTC) -> HTTP-date for If-Unmodified-Since, or None if not parseable."""
    import datetime
    m = _ISO.match(iso) if isinstance(iso, str) else None
    if not m:
        return None
    try:
        d = datetime.datetime(*[int(x) for x in m.groups()])
    except ValueError:
        return None
    return "%s, %02d %s %04d %02d:%02d:%02d GMT" % (_DAYS[d.weekday()], d.day, _MONTHS[d.month - 1], d.year,
                                                    d.hour, d.minute, d.second)


class SalesforceHTTP:
    def __init__(self, config, transport=None, sleep=time.sleep, rand=random.random, clock=time.time, usage_ttl=900):
        self.cfg = config
        self._transport = transport or urllib_transport
        self._sleep, self._rand, self._clock, self.usage_ttl = sleep, rand, clock, usage_ttl
        self._secret = None
        self.used = self.total = self.seen_at = None

    # ---- daily API limit bookkeeping ----
    @property
    def remaining(self):
        """Daily API requests left as last reported by Salesforce (None if unknown or older than usage_ttl)."""
        if self.total is None or self._clock() - self.seen_at > self.usage_ttl:
            return None
        return max(0, self.total - self.used)

    def _note_usage(self, headers):
        v = next((val for k, val in (headers or {}).items() if str(k).lower() == "sforce-limit-info"), None)
        m = _USAGE.search(v) if isinstance(v, str) else None
        if m:
            self.used, self.total, self.seen_at = int(m.group(1)), int(m.group(2)), self._clock()

    def note_limits_payload(self, data):
        d = (data or {}).get("DailyApiRequests") if isinstance(data, dict) else None
        if isinstance(d, dict) and isinstance(d.get("Max"), int) and isinstance(d.get("Remaining"), int):
            self.total, self.used, self.seen_at = d["Max"], d["Max"] - d["Remaining"], self._clock()

    # ---- auth ----
    def _token(self, refresh=False):
        fn = self.cfg.token_provider
        if not callable(fn):
            raise AuthRequired("no token provider configured")
        self._same_instance(fn)
        try:
            if refresh:
                rf = getattr(fn, "refresh", None)
                if not callable(rf):
                    raise AuthRequired("access token rejected and no refresh is available; sign in again")
                tok = rf()
            else:
                tok = fn()
        except AuthRequired:
            raise
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        self._same_instance(fn)       # an OAuth provider learns its instance_url while fetching: check again
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        tok = tok.strip()
        if re.search(r"\s", tok) or not tok.isascii():
            raise AuthRequired("token has invalid characters")     # header-injection guard
        self._secret = tok
        return tok

    def _same_instance(self, fn):
        inst = getattr(fn, "instance_url", None)
        if inst and inst != self.cfg.instance_url:
            raise DisallowedRequest("token was issued for a different instance")   # never send it to another host

    def _delay(self, attempt, headers):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        ra = next((v for k, v in (headers or {}).items() if str(k).lower() == "retry-after"), 0)
        try:
            d = max(d, min(float(ra), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def _raise_for(self, status, raw, headers):
        codes, msg = [], ""
        try:
            data = json.loads(raw.decode("utf-8")) if raw else None
        except (ValueError, UnicodeDecodeError):
            data = None
        if isinstance(data, list):
            codes = [str(e.get("errorCode", ""))[:60] for e in data[:5] if isinstance(e, dict)]
            msg = " ".join(str(e.get("message", "")) for e in data[:2] if isinstance(e, dict))
        text = "%s %s" % (",".join(c for c in codes if c), self._safe(msg)[:200])
        text = text.strip() or "no details"
        if status == 401:
            raise AuthRequired("unauthorized (%s)" % text)
        if status == 403 and "REQUEST_LIMIT_EXCEEDED" in codes:
            raise ApiLimitReached("daily API request limit exceeded")
        if status == 403:
            raise AccessDenied("forbidden (%s)" % text)
        if status == 404:
            raise NotFound("not found")
        if status == 412:
            raise Conflict("record changed since the draft was made (precondition failed)")
        if status == 429:
            raise RateLimited("rate limited")
        if status in (400, 405, 409, 415):
            raise BadRequest("bad request (%s)" % text)
        raise ServerError("server error %d" % status)

    def request(self, method, path, params=None, body=None, write=False, extra_headers=None):
        """Perform an allow-listed request; returns (parsed JSON or {}, response headers)."""
        kind = classify(method, path, self.cfg.api_version, self.cfg.allow_delete)
        if (kind in ("write", "delete")) != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        if not self.cfg.instance_url:
            raise DisallowedRequest("instance_url is not configured")
        if path.endswith("/limits") is False and self.remaining is not None and self.remaining < self.cfg.min_api_remaining:
            raise ApiLimitReached("daily API allowance nearly used up (%d left); refusing further calls" % self.remaining)
        url = self.cfg.instance_url + path + ("?" + urlencode(params) if params else "")
        u = urlsplit(url)
        if u.scheme != "https" or u.netloc != self.cfg.instance_url[len("https://"):]:
            raise DisallowedRequest("host not allowed")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        token, attempt, refreshed = self._token(), 0, False
        while True:
            hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json",
                    "User-Agent": "tara-salesforce/0.1", "Sforce-Call-Options": "client=tara-salesforce"}
            if data is not None:
                hdrs["Content-Type"] = "application/json"
            hdrs.update(extra_headers or {})
            log.debug("salesforce %s %s", method, path)     # no headers, no query, no body
            try:
                status, rh, raw = self._transport(method, url, hdrs, data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # request may have reached Salesforce: never auto-retry
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            self._note_usage(rh)
            if len(raw) > self.cfg.max_response_bytes:
                raise BadRequest("response too large")
            if status == 401 and not refreshed:
                refreshed = True          # a 401 means the request was NOT processed: safe to retry once
                token = self._token(refresh=True)
                continue
            if status in (429, 502, 503, 504) and not write and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            if 200 <= status < 300:
                if not raw:
                    return {}, rh
                try:
                    return json.loads(raw.decode("utf-8")), rh
                except (ValueError, UnicodeDecodeError):
                    raise ServerError("invalid JSON in response") from None
            if write and status >= 500:
                e = ServerError("server error %d on a write; outcome unknown" % status)
                e.uncertain = True
                raise e
            self._raise_for(status, raw, rh)
