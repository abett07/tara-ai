"""Shared test helpers: fake transport, fake token provider, factory. No network, no real secrets, no real accounts."""
import json
import os
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_onedrive import (ApprovalGate, MemoryDeltaStore, OneDriveConfig, TransportError, create_onedrive)  # noqa: E402,F401

TOKEN = "eyJFAKEHEADER123.FAKEPAYLOAD456.FAKESIGNATURE789"     # JWT-shaped, fake
TOKEN2 = "eyJFAKEREFRESHED1.FAKEPAYLOAD222.FAKESIGNATURE333"
DRIVE = "b!FAKEdrive_0001-abc"
DRIVE2 = "b!FAKEdrive_0002-xyz"
SITE = "contoso.example.invalid,11111111-2222-3333-4444-555555555555,66666666-7777-8888-9999-000000000000"
ITEM = "01FAKEITEM000000000000000001"
ITEM2 = "01FAKEITEM000000000000000002"
FOLDER = "01FAKEFOLDER00000000000000001"
B = "https://graph.microsoft.com/v1.0"
DL = "https://contoso-my.sharepoint.com/personal/fake/_layouts/15/download.aspx?tempauth=FAKETEMPAUTHVALUE123"
READ_SCOPES = ["Files.Read.All", "Sites.Read.All"]
WRITE_SCOPES = ["Files.ReadWrite.All"]


def jr(obj, status=200, headers=None):
    return (status, headers or {}, json.dumps(obj).encode())


def gerr(status, message="boom", code=None, rid=None, headers=None):
    e = {"code": code or "Error", "message": message}
    if rid:
        e["innerError"] = {"request-id": rid, "date": "2026-12-13T00:00:00"}
    return jr({"error": e}, status, headers)


def item(i="1", name="report.txt", folder=False, size=5, **kw):
    it = {"id": "01FAKEITEM%018d" % int(i), "name": name, "size": size, "eTag": '"{FAKE-ETAG-%s},1"' % i,
          "createdDateTime": "2026-12-01T10:00:00Z", "lastModifiedDateTime": "2026-12-02T10:00:00Z",
          "webUrl": "https://contoso.example.invalid/doc/" + str(i),
          "parentReference": {"driveId": DRIVE, "id": FOLDER, "path": "/drive/root:"},
          "createdBy": {"user": {"displayName": "Alex Doe", "email": "alex@example.invalid", "id": "u1"}},
          "lastModifiedBy": {"user": {"displayName": "Sam Roe"}}}
    if folder:
        it["folder"] = {"childCount": 3}
        it.pop("size", None)
    else:
        it["file"] = {"mimeType": "text/plain", "hashes": {"quickXorHash": "FAKEQX=="}}
    it.update(kw)
    return it


def rd(path, mode="rb"):
    with open(path, mode) as fh:
        return fh.read()


def wr(path, data="", mode="w"):
    with open(path, mode) as fh:
        fh.write(data)


class Clock:
    def __init__(self, t=1_800_000_000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


class FakeTransport:
    """Pops queued responses (tuples or Exceptions) or calls fallback(method, url, headers, body). calls[] records
    method, url, headers, raw body and parsed JSON (if any)."""

    def __init__(self, responses=(), fallback=None):
        self.responses, self.calls, self.fallback = list(responses), [], fallback

    def __call__(self, method, url, headers, timeout, max_bytes, body=None):
        j = None
        if body and headers.get("Content-Type", "").startswith("application/json"):
            j = json.loads(body.decode())
        self.calls.append({"method": method, "url": url, "headers": dict(headers), "body": body, "json": j,
                           "max_bytes": max_bytes})
        if self.responses:
            r = self.responses.pop(0)
        elif self.fallback:
            r = self.fallback(method, url, headers, body)
        else:
            raise AssertionError("unexpected request: %s %s" % (method, url))
        if isinstance(r, Exception):
            raise r
        return r

    @property
    def last(self):
        return self.calls[-1]


def make(responses=(), enabled=True, writes=False, scopes=None, token=TOKEN, clock=None, fallback=None, **cfg):
    """-> (OneDrive facade, FakeTransport, sleeps list, provider calls list)."""
    provider_calls, sleeps = [], []

    def provider(refresh=False):
        provider_calls.append(refresh)
        return TOKEN2 if refresh else token
    if scopes is None:
        scopes = READ_SCOPES + (WRITE_SCOPES if writes else [])
    cfg.setdefault("token_provider", provider)
    c = OneDriveConfig(enabled=enabled, writes_enabled=writes, granted_scopes=scopes, base_delay=0.01, **cfg)
    tr = FakeTransport(responses, fallback)
    od = create_onedrive(c, transport=tr, sleep=sleeps.append, rand=lambda: 0.0, clock=clock or Clock())
    return od, tr, sleeps, provider_calls


class TmpCase(unittest.TestCase):
    """Gives each test a private download_dir / upload_dir under a temp root (removed afterwards)."""

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="tara_od_test_")
        self.down = os.path.join(self.root, "down")
        self.up = os.path.join(self.root, "up")
        os.mkdir(self.down)
        os.mkdir(self.up)
        self.addCleanup(shutil.rmtree, self.root, True)

    def put(self, name, data=b"hello", sub=None):
        d = self.up if sub is None else os.path.join(self.up, sub)
        os.makedirs(d, exist_ok=True)
        p = os.path.join(d, name)
        with open(p, "wb") as fh:
            fh.write(data)
        return p
