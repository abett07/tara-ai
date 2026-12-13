"""Test helpers: fake transport (no network) and fixtures. Tokens here are FAKE."""
import json

from tara_notion import ApprovalGate, NotionConfig, NotionHTTP, NotionTools

FAKE_TOKEN = "secret_FAKEFAKEFAKEFAKE1234"
P1 = "11111111-2222-3333-4444-555555555555"
P2 = "aaaaaaaabbbbccccddddeeeeeeeeeeee"       # undashed form
DB = "99999999-8888-7777-6666-555555555555"


class FakeTransport:
    """Scripted responses: list of (status, headers, body) or Exception, consumed in order.
    A callable entry is called with the request dict."""

    def __init__(self, script=()):
        self.script, self.calls = list(script), []

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        self.calls.append({"method": method, "url": url, "headers": headers,
                           "body": json.loads(body) if body else None})
        if not self.script:
            raise AssertionError("unexpected request %s %s" % (method, url))
        item = self.script.pop(0)
        if isinstance(item, Exception):
            raise item
        if callable(item):
            item = item(self.calls[-1])
        status, hdrs, data = item
        if not isinstance(data, (bytes, bytearray)):
            data = json.dumps(data).encode("utf-8")
        return status, hdrs, data


def ok(data, status=200, headers=None):
    return (status, headers or {}, data)


def err(status, code="x", message="boom", headers=None):
    return (status, headers or {}, {"object": "error", "status": status, "code": code, "message": message})


def rt(text, href=None):
    return {"type": "text", "plain_text": text, "href": href, "text": {"content": text}}


def block(typ, text="", bid="b1", has_children=False, **extra):
    body = {"rich_text": [rt(text)]}
    body.update(extra)
    return {"object": "block", "id": bid, "type": typ, "has_children": has_children, typ: body}


def page(pid=P1, title="Hello", **props):
    p = {"title": {"type": "title", "title": [rt(title)]}}
    p.update(props)
    return {"object": "page", "id": pid, "url": "https://www.notion.so/x", "archived": False,
            "last_edited_time": "2026-01-01T00:00:00.000Z", "parent": {"type": "workspace", "workspace": True},
            "properties": p}


class Clock:
    def __init__(self, t=1000.0):
        self.t = t

    def __call__(self):
        return self.t


def make(script=(), **cfg):
    """Return (tools, transport, sleeps, gate, clock)."""
    clock = Clock()
    gate = ApprovalGate(clock=clock)
    kw = dict(enabled=True, token_provider=lambda: FAKE_TOKEN, approver=gate, base_delay=0.0)
    kw.update(cfg)
    config = NotionConfig(**kw)
    tr, sleeps = FakeTransport(script), []
    http = NotionHTTP(config, transport=tr, sleep=sleeps.append, rand=lambda: 0.0)
    from tara_notion import DraftStore
    tools = NotionTools(config, http=http, drafts=DraftStore(clock=clock, ttl=config.draft_ttl_seconds), clock=clock)
    return tools, tr, sleeps, gate, clock
