"""Shared test helpers: fake transports, fake tokens, sample payloads, factory. No network, no real secrets."""
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_vanta import ApprovalGate, TransportError, VantaConfig, create_vanta  # noqa: E402,F401

TOKEN = "eyJFAKEHEADER123.FAKEPAYLOAD456.FAKESIGNATURE789"     # JWT-shaped, fake
TOKEN2 = "eyJFAKEREFRESHED1.FAKEPAYLOAD222.FAKESIGNATURE333"
CLIENT_ID = "fake-client-id-0001"
CLIENT_SECRET = "fake-client-secret-0002"
B = "https://api.vanta.com/v1"
READ = ["vanta-api.all:read"]
ALL_SCOPES = ["vanta-api.all:read", "vanta-api.all:write"]
NOW = 1_797_120_000.0      # 2026-12-13T00:00:00Z


def jr(obj, status=200, headers=None):
    return (status, headers or {}, json.dumps(obj).encode())


def empty(status=204, headers=None):
    return (status, headers or {}, b"")


def verr(status, message="boom", code=None, headers=None):
    e = {"message": message}
    if code:
        e["code"] = code
    return jr({"error": e}, status, headers)


def page(items, end=None):
    """ASSUMED Vanta list shape."""
    return jr({"results": {"data": items, "pageInfo": {"endCursor": end, "hasNextPage": end is not None}}})


def vtest(i="1", status="OK", **kw):
    t = {"id": "test" + i, "name": "Test " + i, "category": "ACCESS", "status": status, "description": "desc " + i,
         "lastTestRunDate": "2026-12-12T10:00:00.000Z", "remediation": "fix " + i}
    t.update(kw)
    return t


def vvuln(i="1", sla="2026-12-20T00:00:00Z", **kw):
    v = {"id": "vuln" + i, "name": "CVE-2026-000" + i, "severity": "HIGH", "slaDeadline": sla, "isFixAvailable": True,
         "targetId": "asset" + i, "description": "desc"}
    v.update(kw)
    return v


def vdoc(i="1", due="2026-12-20", **kw):
    d = {"id": "doc" + i, "title": "Policy " + i, "category": "Policies", "uploadStatus": "NEEDS_UPLOAD", "nextDueDate": due}
    d.update(kw)
    return d


def vperson(i="1", tasks="IN_PROGRESS", **kw):
    p = {"id": "per" + i, "name": {"display": "Person " + i}, "email": "person%s@example.test" % i,
         "employmentStatus": "CURRENT", "tasksSummary": {"status": tasks}}
    p.update(kw)
    return p


def vcomp(i="1", enc=True, **kw):
    c = {"id": "dev" + i, "hostname": "host" + i, "operatingSystem": {"name": "macOS"}, "isEncrypted": enc,
         "hasAntivirus": True, "hasPasswordManager": True, "hasScreenLock": True}
    c.update(kw)
    return c


class Clock:
    def __init__(self, t=NOW):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


class FakeTransport:
    """Pops queued responses (tuples or Exceptions). calls[] records method, url, headers, body, max_bytes."""

    def __init__(self, responses=()):
        self.responses, self.calls = list(responses), []

    def __call__(self, method, url, headers, timeout, max_bytes, body=None):
        self.calls.append({"method": method, "url": url, "headers": dict(headers), "raw": body,
                           "body": json.loads(body.decode()) if body and headers.get("Content-Type", "").startswith("application/json") else None,
                           "max_bytes": max_bytes})
        if not self.responses:
            raise AssertionError("unexpected extra request: %s %s" % (method, url))
        r = self.responses.pop(0)
        if isinstance(r, Exception):
            raise r
        return r

    @property
    def last(self):
        return self.calls[-1]


class RouteTransport:
    """routes: {path_after_/v1: response or list of responses or callable(query)->response}. Records calls."""

    def __init__(self, routes):
        self.routes, self.calls = dict(routes), []

    def __call__(self, method, url, headers, timeout, max_bytes, body=None):
        from urllib.parse import urlsplit, parse_qs
        u = urlsplit(url)
        path = u.path[len("/v1"):]
        self.calls.append({"method": method, "path": path, "query": parse_qs(u.query), "url": url})
        r = self.routes.get(path)
        if r is None:
            return verr(404, "no route")
        if callable(r):
            return r(parse_qs(u.query))
        if isinstance(r, list):
            return r.pop(0)
        return r


def make(responses=(), enabled=True, writes=False, scopes=None, clock=None, token=TOKEN, approver=None, transport=None, **kw):
    """-> (vanta, transport, sleeps). Sleeps are recorded, never performed."""
    clock = clock or Clock()
    tr = transport if transport is not None else FakeTransport(responses)
    sleeps = []
    prov = token if callable(token) else (lambda refresh=False: token)
    cfg = VantaConfig(enabled=enabled, writes_enabled=writes, token_provider=prov,
                      granted_scopes=ALL_SCOPES if scopes is None else scopes, approver=approver, **kw)
    v = create_vanta(cfg, transport=tr, sleep=sleeps.append, rand=lambda: 0.0, clock=clock)
    return v, tr, sleeps
