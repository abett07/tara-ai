"""Test helpers: fake transport (no network), fake token provider, ids and fixtures. Tokens here are FAKE."""
import json
from urllib.parse import parse_qs, urlsplit

from tara_salesforce import (ApprovalGate, DraftStore, SalesforceConfig, SalesforceHTTP, SalesforceProvider,
                             SalesforceTools)

INSTANCE = "https://example-dev.my.salesforce.com"
V = "/services/data/v60.0"
FAKE_TOKEN = "00DFAKE00000000000!FAKETOKEN.fakefakefake"
FAKE_TOKEN2 = "00DFAKE00000000000!SECONDTOKEN.fakefakefake"
ACC, CON, LEAD, OPP, TASK = ("001000000000001AAA", "003000000000001AAA", "00Q000000000001AAA",
                             "006000000000001AAA", "00T000000000001AAA")
ACC2, OPP2 = "001000000000002AAA", "006000000000002AAA"
STAMP = "2026-02-01T10:00:00.000+0000"
IDS = {"Opportunity": [OPP], "Account": [ACC], "Contact": [CON], "Lead": [LEAD]}


class FakeTransport:
    """Scripted responses: list of (status, headers, body) or Exception, consumed in order.
    A callable entry is called with the request dict."""

    def __init__(self, script=()):
        self.script, self.calls, self.fallback = list(script), [], None

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        u = urlsplit(url)
        self.calls.append({"method": method, "url": url, "path": u.path, "query": {k: v[0] for k, v in parse_qs(u.query).items()},
                           "headers": headers, "body_raw": body.decode() if body else "",
                           "body": json.loads(body) if body and body[:1] in (b"{", b"[") else None})
        if not self.script and self.fallback is not None:
            self.script.append(self.fallback(self.calls[-1]))
        if not self.script:
            raise AssertionError("unexpected request %s %s" % (method, url))
        item = self.script.pop(0)
        if isinstance(item, Exception):
            raise item
        if callable(item):
            item = item(self.calls[-1])
        status, hdrs, data = item
        if not isinstance(data, (bytes, bytearray)):
            data = b"" if data is None else json.dumps(data).encode("utf-8")
        return status, hdrs, data


def ok(data, status=200, headers=None):
    return (status, headers or {}, data)


def err(status, code="BAD", message="boom", headers=None):
    return (status, headers or {}, [{"message": message, "errorCode": code}])


def recs(*rows, nxt=None, total=None):
    d = {"totalSize": total if total is not None else len(rows), "done": nxt is None, "records": list(rows)}
    if nxt:
        d["nextRecordsUrl"] = V + "/query/" + nxt
    return d


def rec(otype, rid, **f):
    d = {"attributes": {"type": otype, "url": V + "/sobjects/%s/%s" % (otype, rid)}, "Id": rid}
    d.update(f)
    return d


class Clock:
    def __init__(self, t=1000.0):
        self.t = t

    def __call__(self):
        return self.t


class FakeTokenProvider:
    def __init__(self):
        self.token, self.refreshes, self.instance_url = FAKE_TOKEN, 0, None

    def __call__(self):
        return self.token

    def refresh(self):
        self.refreshes += 1
        self.token = FAKE_TOKEN2
        return self.token


class Env:
    pass


def make(script=(), **cfg):
    """Return an Env with tools, transport (tr), sleeps, gate, clock, tp (token provider), http, provider."""
    e = Env()
    e.clock = Clock()
    e.gate, e.tp = ApprovalGate(clock=e.clock), FakeTokenProvider()
    kw = dict(enabled=True, instance_url=INSTANCE, token_provider=e.tp, approver=e.gate, base_delay=0.0)
    kw.update(cfg)
    e.config = SalesforceConfig(**kw)
    e.tr, e.sleeps = FakeTransport(script), []
    e.http = SalesforceHTTP(e.config, transport=e.tr, sleep=e.sleeps.append, rand=lambda: 0.0, clock=e.clock)
    e.provider = SalesforceProvider(e.http)
    e.tools = SalesforceTools(e.config, e.provider, drafts=DraftStore(clock=e.clock, ttl=e.config.draft_ttl_seconds),
                              clock=e.clock)
    return e


def approve(e, draft, action):
    return e.gate.grant(draft["draft_id"], draft["payload_sha256"], action)
