"""Test helpers: fake transport (no network), stub provider and fixtures. Tokens here are FAKE."""
import json

from tara_crm import (ApprovalGate, CrmConfig, CrmProvider, CrmTools, DraftStore, HubspotHTTP, HubspotProvider)

FAKE_TOKEN = "pat-na1-FAKEFAKE-0000-1111-2222-333344445555"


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


def err(status, message="boom", headers=None):
    return (status, headers or {}, {"status": "error", "message": message, "category": "X"})


def hs(rid, archived=False, **props):
    return {"id": str(rid), "properties": props, "createdAt": "2026-01-01T00:00:00.000Z",
            "updatedAt": "2026-02-01T00:00:00.000Z", "archived": archived}


class Clock:
    def __init__(self, t=1000.0):
        self.t = t

    def __call__(self):
        return self.t


def make(script=(), **cfg):
    """HubSpot-backed tools. Return (tools, transport, sleeps, gate, clock)."""
    clock = Clock()
    gate = ApprovalGate(clock=clock)
    kw = dict(enabled=True, token_provider=lambda: FAKE_TOKEN, approver=gate, base_delay=0.0)
    kw.update(cfg)
    config = CrmConfig(**kw)
    tr, sleeps = FakeTransport(script), []
    http = HubspotHTTP(config, transport=tr, sleep=sleeps.append, rand=lambda: 0.0)
    provider = HubspotProvider(http, now=lambda: 1767225600)
    tools = CrmTools(config, provider, drafts=DraftStore(clock=clock, ttl=config.draft_ttl_seconds), clock=clock)
    return tools, tr, sleeps, gate, clock


class StubProvider(CrmProvider):
    """Returns whatever records it is given (even fields it should not): the tools layer must filter."""
    name = "stub"
    supports_writes = True

    def __init__(self, records=(), nxt=None):
        self.records, self.nxt, self.calls, self.applied = list(records), nxt, [], []

    def _r(self, *a):
        self.calls.append(a)
        return list(self.records), self.nxt

    def search(self, otype, query, fields, limit, cursor):
        return self._r("search", otype, query, tuple(fields), limit, cursor)

    def get(self, otype, oid, fields):
        self.calls.append(("get", otype, oid, tuple(fields)))
        return self.records[0]

    def list(self, otype, fields, limit, cursor):
        return self._r("list", otype, tuple(fields), limit, cursor)

    def related(self, otype, oid, to_type, fields, limit, cursor):
        return self._r("related", otype, oid, to_type, tuple(fields), limit, cursor)

    def pipelines(self):
        return [{"id": "p1", "label": "Sales", "stages": [{"id": "s1", "label": "New", "order": 0}]}]

    def apply(self, kind, payload):
        self.applied.append((kind, payload))
        return {"id": "99"}


def stub_tools(records=(), nxt=None, **cfg):
    kw = dict(enabled=True)
    kw.update(cfg)
    c = CrmConfig(**kw)
    p = StubProvider(records, nxt)
    return CrmTools(c, p), p


def rec(rid="1", created=None, updated=None, **props):
    return {"id": rid, "properties": props, "created": created, "updated": updated}
