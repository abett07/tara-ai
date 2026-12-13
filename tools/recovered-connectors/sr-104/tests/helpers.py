import json
import unittest

from tara_whatsapp import (ApprovalGate, GraphHTTP, MessageStore, WebhookProcessor, WhatsAppConfig, WhatsAppTools,
                           sign)

NOW = 1800000000
PHONE_ID = "1055550123456"
WABA = "2055550123456"
NUM = "15551230001"
NUM2 = "15551230002"
OTHER = "15559990000"
TOKEN = "EAAFAKETESTTOKEN0000000000000000"
SECRET = "fake-app-secret"
VERIFY = "fake-verify-token"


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
        self.calls.append({"method": method, "url": url, "headers": headers,
                           "body": json.loads(body) if body else None, "max_bytes": max_bytes})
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


def err(status, code=None, message="boom", headers=None):
    return (status, headers or {}, json.dumps({"error": {"message": message, "code": code}}).encode())


def make_cfg(**kw):
    kw.setdefault("enabled", True)
    kw.setdefault("phone_number_id", PHONE_ID)
    kw.setdefault("waba_id", WABA)
    kw.setdefault("token_provider", lambda: TOKEN)
    kw.setdefault("app_secret_provider", lambda: SECRET)
    kw.setdefault("verify_token_provider", lambda: VERIFY)
    kw.setdefault("allowed_numbers", [NUM, NUM2])
    return WhatsAppConfig(**kw)


class Stack:
    pass


def make_stack(test, **kw):
    s = Stack()
    s.clock = Clock()
    s.gate = ApprovalGate(s.clock)
    kw.setdefault("approver", s.gate)
    kw.setdefault("allowed_templates", ["order_update"])
    kw.setdefault("writes_enabled", True)
    s.cfg = make_cfg(**kw)
    s.store = MessageStore(":memory:", s.clock)
    test.addCleanup(s.store.close)
    s.transport = FakeTransport()
    s.graph = GraphHTTP(s.cfg, s.transport, sleep=lambda x: None, rand=lambda: 0.0)
    s.tools = WhatsAppTools(s.cfg, s.store, s.graph, clock=s.clock)
    s.proc = WebhookProcessor(s.cfg, s.store, s.clock)
    return s


def inbound(stack, wamid, wa=NUM, text="hello", ts=None):
    return stack.store.add_message(wamid, wa, "in", "text", text, NOW - 60 if ts is None else ts)


def event(messages=None, statuses=None, pid=PHONE_ID, contacts=None):
    value = {"messaging_product": "whatsapp", "metadata": {"display_phone_number": "15550000000",
                                                           "phone_number_id": pid}}
    if messages is not None:
        value["messages"] = messages
    if statuses is not None:
        value["statuses"] = statuses
    if contacts is not None:
        value["contacts"] = contacts
    return {"object": "whatsapp_business_account", "entry": [{"id": WABA, "changes": [
        {"field": "messages", "value": value}]}]}


def text_msg(wamid, wa=NUM, body="hi", ts=NOW - 30):
    return {"from": wa, "id": wamid, "timestamp": str(ts), "type": "text", "text": {"body": body}}


def post(proc, payload, secret=SECRET):
    raw = json.dumps(payload).encode()
    return proc.handle_post(raw, sign(secret, raw))


class Base(unittest.TestCase):
    def setUp(self):
        self.s = make_stack(self)
