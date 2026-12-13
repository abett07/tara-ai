"""Sends one request with careful retry rules.

Retried (the request provably was not processed): connection refused / DNS failure, HTTP 429 and HTTP 503, with
exponential backoff or the server's Retry-After (waits at most max_retry_wait, else gives up and reports it).
NOT retried (it may have been delivered): timeouts, connection resets, 500/502/504 and other 5xx: reported as
"uncertain". 4xx other than 429 are rejected without retry. Nothing here ever logs a URL, topic or token.
"""
import time

from .backends import make_backend
from .errors import PushError, TransportError
from .redact import redact
from .tokens import load_token
from .transport import urllib_transport


def parse_retry_after(headers):
    for k, v in (headers or {}).items():
        if k.lower() == "retry-after":
            try:
                n = float(str(v).strip())
            except ValueError:
                return None
            return n if 0 <= n < 86400 else None
    return None


class Sender:
    def __init__(self, cfg, transport=None, clock=time.time, sleep=time.sleep, environ=None, backend=None):
        self.cfg, self.transport, self.clock, self.sleep = cfg, transport or urllib_transport, clock, sleep
        self.environ, self.backend = environ, backend or make_backend(cfg)

    def known_secrets(self):
        """Strings that must never appear in drafts, logs or errors: topic/endpoint and the current token."""
        out = list(self.cfg.secrets())
        try:
            tok = load_token(self.cfg, self.environ)
        except PushError:
            tok = None
        if tok:
            out.append(tok)
        return out

    def _result(self, status, attempts, http_status=None, error=None, retry_after=None):
        return {"status": status, "attempts": attempts, "http_status": http_status, "error_code": error,
                "retry_after": retry_after}

    def send(self, msg):
        cfg = self.cfg
        try:
            token = load_token(cfg, self.environ, required=(cfg.backend == "gotify"))
            req = self.backend.build(msg, token)
        except PushError as e:
            return self._result("failed", 0, error=e.code)
        attempts, delay = 0, cfg.backoff_base
        while True:
            attempts += 1
            can_retry = attempts <= cfg.max_retries
            try:
                status, headers, _body = self.transport(req.method, req.url, req.headers, req.body,
                                                        cfg.timeout, cfg.max_response_bytes)
            except TransportError as e:
                if e.definitely_not_sent:
                    if e.retryable and can_retry:
                        self.sleep(min(delay, cfg.backoff_max))
                        delay = max(delay * 2, 0.0)
                        continue
                    return self._result("failed", attempts, error=e.code)
                return self._result("uncertain", attempts, error=e.code)
            except Exception:  # noqa: BLE001 - a broken custom transport must not leak details
                return self._result("uncertain", attempts, error="transport_exception")
            if self.backend.ok(status):
                return self._result("sent", attempts, status)
            if status in (429, 503):
                ra = parse_retry_after(headers)
                wait = ra if ra is not None else min(delay, cfg.backoff_max)
                if can_retry and wait <= cfg.max_retry_wait:
                    self.sleep(wait)
                    delay = delay * 2
                    continue
                return self._result("failed", attempts, status, "rate_limited" if status == 429 else "unavailable", ra)
            if status >= 500:
                return self._result("uncertain", attempts, status, "server_error")
            if status in (401, 403):
                return self._result("failed", attempts, status, "auth_failed")
            return self._result("failed", attempts, status, "rejected")
