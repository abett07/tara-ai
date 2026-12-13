"""Default HTTP transport (urllib). Tests inject a fake instead. No redirects, no proxies, no cookies."""
import socket
import ssl
import urllib.error
import urllib.request

from .errors import ConnectFailed, ResponseTooLarge, TimedOut, TlsFailed, TransportError


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **kw):
        return None


def classify_exception(exc):
    """Map a low-level failure to a TransportError that says whether the request could have been delivered."""
    reason = exc.reason if isinstance(exc, urllib.error.URLError) else exc
    if isinstance(reason, ssl.SSLCertVerificationError):
        return TlsFailed("TLS certificate verification failed")
    if isinstance(reason, (socket.timeout, TimeoutError)):
        return TimedOut("timed out")
    if isinstance(reason, (ConnectionRefusedError, socket.gaierror)):
        return ConnectFailed("could not connect")
    if isinstance(reason, OSError) and getattr(reason, "errno", None) in (101, 113, 51, 65):  # net/host unreachable
        return ConnectFailed("could not connect")
    return TransportError("transport error")


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Returns (status, headers, body bytes). 3xx responses are returned as-is (never followed)."""
    req = urllib.request.Request(url, data=body, method=method, headers=dict(headers))
    opener = urllib.request.build_opener(_NoRedirect, urllib.request.ProxyHandler({}))
    try:
        with opener.open(req, timeout=timeout) as resp:
            data = resp.read(max_bytes + 1)
            status, hdrs = resp.status, dict(resp.headers.items())
    except urllib.error.HTTPError as e:
        try:
            data = e.read(max_bytes + 1)
            status, hdrs = e.code, dict(e.headers.items()) if e.headers else {}
        finally:
            e.close()
    except Exception as e:  # noqa: BLE001 - classified, original message dropped (may contain the URL)
        raise classify_exception(e) from None
    if len(data) > max_bytes:
        raise ResponseTooLarge("response too large")
    return status, hdrs, data
