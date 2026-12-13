"""Test helpers: fake transport (no network) and fixtures. Tokens here are FAKE."""
import json
import os
import tempfile

from tara_canva import ApprovalGate, CanvaConfig, CanvaHTTP, CanvaTools, DraftStore

FAKE_TOKEN = "FAKEtoken-0123456789abcdef"
D1 = "DAFAKE000001"
F1 = "FAFAKE000001"
F2 = "FAFAKE000002"
BT = "BAFAKE000001"
PNG = b"\x89PNG\r\n\x1a\n" + b"0" * 32
PDF = b"%PDF-1.7\n" + b"0" * 32
EXP_URL = "https://export-download.canva.com/fake/file-1.pdf?X-Amz-Signature=FAKESIG0000"


class FakeTransport:
    """Scripted responses: list of (status, headers, body) or Exception, consumed in order.
    A callable entry is called with the request dict."""

    def __init__(self, script=()):
        self.script, self.calls = list(script), []

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        parsed = None
        if body and headers.get("Content-Type") == "application/json":
            parsed = json.loads(body)
        self.calls.append({"method": method, "url": url, "headers": headers, "raw": body, "body": parsed,
                           "max_bytes": max_bytes})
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
    return (status, headers or {}, {"code": code, "message": message})


def design(did=D1, title="Poster", **kw):
    d = {"id": did, "title": title, "page_count": 2, "created_at": 1700000000, "updated_at": 1700000100,
         "urls": {"edit_url": "https://www.canva.com/design/x/edit", "view_url": "https://www.canva.com/design/x/view"}}
    d.update(kw)
    return d


class Clock:
    def __init__(self, t=1000.0):
        self.t = t

    def __call__(self):
        return self.t

    def sleep(self, s):
        self.t += s


def make(script=(), **cfg):
    """Return (tools, transport, sleeps, gate, clock). Time is fake: sleeping advances the clock."""
    clock = Clock()
    sleeps = []

    def sleep(s):
        sleeps.append(s)
        clock.sleep(s)
    gate = ApprovalGate(clock=clock)
    kw = dict(enabled=True, token_provider=lambda: FAKE_TOKEN, approver=gate, base_delay=0.0)
    kw.update(cfg)
    config = CanvaConfig(**kw)
    tr = FakeTransport(script)
    http = CanvaHTTP(config, transport=tr, sleep=sleep, rand=lambda: 0.0)
    tools = CanvaTools(config, http=http, drafts=DraftStore(clock=clock, ttl=config.draft_ttl_seconds), clock=clock,
                       sleep=sleep, mono=clock)
    return tools, tr, sleeps, gate, clock


def tmpdir(test):
    d = tempfile.TemporaryDirectory()
    test.addCleanup(d.cleanup)
    return os.path.realpath(d.name)


def readb(path):
    with open(path, "rb") as fh:
        return fh.read()


def writeb(path, data=b""):
    with open(path, "wb") as fh:
        fh.write(data)
