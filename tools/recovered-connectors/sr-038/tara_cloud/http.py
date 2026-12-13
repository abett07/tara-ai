"""HTTP client for the self-hosted backends: host allow-list, http only for private/tailnet hosts, no redirects,
size caps, 429/Retry-After handling, and no automatic retry of uncertain (non-idempotent) requests. The transport
is injectable, so tests never touch a network."""
import time
import urllib.error
import urllib.request
from collections import namedtuple
from urllib.parse import urlsplit

from .config import is_private_host, is_public_cloud_host
from .errors import (BackendError, BackendNotAllowed, NotFound, PreconditionFailed, RateLimited, ResponseTooLarge,
                     TransportError)
from .redact import log_url, redact

Response = namedtuple("Response", "status headers body")
USER_AGENT = "TaraCloud/0.1 (self-hosted sync; no telemetry)"


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Default transport: returns (status, headers, body). Redirects are NOT followed."""
    req = urllib.request.Request(url, data=body, method=method, headers=dict(headers))
    opener = urllib.request.build_opener(_NoRedirect)
    try:
        with opener.open(req, timeout=timeout) as r:
            status, hdrs, data = r.status, dict(r.headers.items()), r.read(max_bytes + 1)
    except urllib.error.HTTPError as e:
        status, hdrs, data = e.code, dict(e.headers.items()), e.read(max_bytes + 1)
    except (urllib.error.URLError, OSError, ValueError) as e:
        raise TransportError("network error: " + redact(type(e).__name__)) from None
    return status, hdrs, data


def parse_retry_after(value):
    try:
        return max(0.0, float(str(value).strip()))
    except (TypeError, ValueError):
        return None


class HttpClient:
    def __init__(self, config, transport=None, sleep=time.sleep):
        self.cfg, self.transport, self.sleep = config, transport or urllib_transport, sleep

    def check_url(self, url):
        try:
            u = urlsplit(url)
            host = u.hostname
        except ValueError:
            raise BackendNotAllowed("invalid URL") from None
        if u.scheme not in ("http", "https") or not host or u.username or u.password:
            raise BackendNotAllowed("URL must be http(s) without embedded credentials")
        if not self.cfg.host_allowed(host):
            raise BackendNotAllowed("host is not on the allow-list: " + redact(host))
        if is_public_cloud_host(host) and not self.cfg.allow_public_cloud:
            raise BackendNotAllowed("public cloud hosts need allow_public_cloud=True (privacy opt-in)")
        if u.scheme == "http" and not is_private_host(host):
            raise BackendNotAllowed("plain http is only allowed to loopback/private/tailnet hosts")
        return u

    def request(self, method, url, headers=None, body=None, idempotent=False, max_bytes=None):
        """Return Response. Retries: 429 always (request was refused); 5xx/network errors only if idempotent."""
        self.check_url(url)
        max_bytes = max_bytes or self.cfg.max_object_bytes
        hdrs = {"User-Agent": USER_AGENT}
        hdrs.update(headers or {})
        attempt = 0
        while True:
            try:
                status, rh, data = self.transport(method, url, hdrs, body, self.cfg.timeout, max_bytes)
            except TransportError:
                if idempotent and attempt < self.cfg.max_retries:
                    attempt += 1
                    self.sleep(min(self.cfg.max_retry_wait, 0.5 * attempt))
                    continue
                raise
            rh = {str(k).lower(): str(v) for k, v in (rh or {}).items()}
            data = data if isinstance(data, (bytes, bytearray)) else b""
            if len(data) > max_bytes:
                raise ResponseTooLarge("response exceeds %d bytes" % max_bytes)
            if status == 429 or (status == 503 and idempotent and "retry-after" in rh):
                wait = parse_retry_after(rh.get("retry-after"))
                wait = 1.0 * (attempt + 1) if wait is None else wait
                if wait > self.cfg.max_retry_wait or attempt >= self.cfg.max_retries:
                    raise RateLimited("rate limited by %s" % log_url(url), retry_after=wait)
                attempt += 1
                self.sleep(wait)
                continue
            if status >= 500 and idempotent and attempt < self.cfg.max_retries:
                attempt += 1
                self.sleep(min(self.cfg.max_retry_wait, 0.5 * attempt))
                continue
            return Response(status, rh, bytes(data))


def raise_for_status(resp, what, idempotent=True):
    """Map an unexpected status to a CloudError (messages carry no body text)."""
    s = resp.status
    if s == 404:
        raise NotFound("%s: not found" % what)
    if s in (409, 412):
        raise PreconditionFailed("%s: precondition failed (%d)" % (what, s))
    if s in (401, 403):
        raise BackendError("%s: authentication/permission denied (%d)" % (what, s), s)
    e = BackendError("%s: unexpected HTTP status %d" % (what, s), s)
    e.uncertain = s >= 500 and not idempotent
    raise e
