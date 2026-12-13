"""Test helpers: fake clock, scripted fake transport (no network), config/stack builders. Fake secrets only."""
import json
import unittest

from tara_push import PushConfig, create_push
from tara_push.errors import TransportError

HOST = "pi.tail1234.ts.net"
SERVER = "https://pi.tail1234.ts.net"
TOPIC = "tara-test-topic-xyz"
TOKEN = "tk_fake_test_token_0001"
T0 = 1800000000.0        # 2027-01-15 08:00:00 UTC
HOUR = 3600.0


class Clock:
    def __init__(self, t=T0):
        self.t, self.slept = t, []

    def __call__(self):
        return self.t

    def sleep(self, s):
        self.slept.append(s)
        self.t += s



def new_clock(t=T0):
    return Clock(t)


class FakeTransport:
    """script: list of (status, headers) | Exception; last item repeats. Records every call."""

    def __init__(self, script=None):
        self.script, self.calls = list(script or [(200, {})]), []

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        self.calls.append({"method": method, "url": url, "headers": dict(headers), "body": body,
                           "timeout": timeout, "max_bytes": max_bytes})
        item = self.script.pop(0) if len(self.script) > 1 else self.script[0]
        if isinstance(item, Exception):
            raise item
        status, hdrs = item
        return status, hdrs, b"{}"

    def docs(self):
        return [json.loads(c["body"].decode("ascii")) for c in self.calls]


def cfg_kwargs(**kw):
    base = dict(enabled=True, writes_enabled=True, backend="ntfy", server_url=SERVER, topic=TOPIC,
                allowed_hosts=[HOST], backoff_base=1.0, max_retries=2, utc_offset_minutes=0)
    base.update(kw)
    return base


class Base(unittest.TestCase):
    def build(self, script=None, environ=None, **kw):
        self.clock = new_clock(kw.pop("t", T0))
        self.transport = FakeTransport(script)
        self.cfg = PushConfig(**cfg_kwargs(**kw))
        env = {} if environ is None else environ
        self.tools, self.reg, self.notifier, self.log, self.gate = create_push(
            self.cfg, self.transport, self.clock, self.clock.sleep, env)
        self.addCleanup(self.log.close)
        return self
