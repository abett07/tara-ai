import base64
import json
import unittest

from tara_rcs import (ApprovalGate, MessageStore, RbmHTTP, RcsConfig, RcsTools, WebhookProcessor, sign)

NOW = 1800000000          # 2027-01-15T08:00:00Z
AGENT = "tara_test_agent@rbm.goog"
NUM = "+15551230001"
NUM2 = "+15551230002"
OTHER = "+15559990000"
TOKEN = "ya29.FAKETESTTOKEN00000000000000"
SECRET = "fake-webhook-secret"
CLIENT_TOKEN = "fake-client-token"
HOST = "media.example.test"


class Clock:
    def __init__(self, t=NOW):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


class FakeTransport:
    """Queue of responses: (status, headers, body) tuples, dicts (200 JSON), bytes (200 raw) or Exceptions."""

    def __init__(self, *responses):
        self.queue, self.calls = list(responses), []

    def add(self, *r):
        self.queue.extend(r)

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        try:
            parsed = json.loads(body) if body else None
        except ValueError:
            parsed = None
        self.calls.append({"method": method, "url": url, "headers": headers, "raw_body": body,
                           "body": parsed, "max_bytes": max_bytes})
        if not self.queue:
            raise AssertionError("unexpected request: %s %s" % (method, url))
        r = self.queue.pop(0)
        if isinstance(r, Exception):
            raise r
        if isinstance(r, dict):
            return 200, {}, json.dumps(r).encode()
        if isinstance(r, bytes):
            return 200, {}, r
        return r


def err(status, st=None, message="boom", headers=None):
    return (status, headers or {}, json.dumps({"error": {"code": status, "message": message, "status": st}}).encode())


def sent_ok(mid="x"):
    return {"name": "phones/+15551230001/agentMessages/" + mid, "sendTime": "2027-01-15T08:00:00Z"}


def make_cfg(**kw):
    kw.setdefault("enabled", True)
    kw.setdefault("agent_id", AGENT)
    kw.setdefault("token_provider", lambda: TOKEN)
    kw.setdefault("webhook_secret_provider", lambda: SECRET)
    kw.setdefault("client_token_provider", lambda: CLIENT_TOKEN)
    kw.setdefault("allowed_numbers", [NUM, NUM2])
    kw.setdefault("allowed_url_hosts", [HOST])
    return RcsConfig(**kw)


class Stack:
    pass


class FakeSms:
    def __init__(self, fail=None):
        self.calls, self.fail = [], fail

    def send(self, number, text):
        self.calls.append((number, text))
        if self.fail:
            raise self.fail
        return "sms-ref-1"


def make_stack(test, **kw):
    s = Stack()
    s.clock = Clock()
    s.gate = ApprovalGate(s.clock)
    sms = kw.pop("sms", None)
    kw.setdefault("approver", s.gate)
    kw.setdefault("writes_enabled", True)
    s.cfg = make_cfg(**kw)
    s.store = MessageStore(":memory:", s.clock)
    test.addCleanup(s.store.close)
    s.transport = FakeTransport()
    s.rbm = RbmHTTP(s.cfg, s.transport, sleep=lambda x: None, rand=lambda: 0.0)
    s.sms = sms
    s.tools = RcsTools(s.cfg, s.store, s.rbm, clock=s.clock, sms=sms)
    s.proc = WebhookProcessor(s.cfg, s.store, s.clock)
    return s


def optin(stack, number=NUM, source="web form 2027-01-10"):
    stack.store.set_optin(number, source, NOW - 100)


def approve(stack, draft):
    return stack.gate.grant(draft["draft_id"], draft["payload_sha256"], draft["action"])


def iso(ts):
    import time
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(ts))


def ev_text(mid, number=NUM, text="hi", ts=NOW - 30, agent=AGENT):
    return {"agentId": agent, "senderPhoneNumber": number, "messageId": mid, "sendTime": iso(ts), "text": text}


def envelope(event):
    data = base64.b64encode(json.dumps(event).encode()).decode()
    return {"message": {"data": data, "messageId": "pubsub-1"}, "subscription": "projects/x/subscriptions/y"}


def post(proc, event, secret=SECRET, wrap=True):
    raw = json.dumps(envelope(event) if wrap else event).encode()
    return proc.handle_post(raw, sign(secret, raw))


class Base(unittest.TestCase):
    def setUp(self):
        self.s = make_stack(self)
