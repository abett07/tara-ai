"""Shared test helpers: fake transport, fake token provider, teams factory. No network, no real secrets."""
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_teams import (ApprovalGate, TeamsConfig, TransportError, create_teams)  # noqa: E402,F401

TOKEN = "eyJFAKEHEADER123.FAKEPAYLOAD456.FAKESIGNATURE789"     # JWT-shaped, fake
TOKEN2 = "eyJFAKEREFRESHED1.FAKEPAYLOAD222.FAKESIGNATURE333"
TEAM = "11111111-2222-3333-4444-555555555555"
TEAM2 = "99999999-2222-3333-4444-555555555555"
CHAN = "19:abcdef0123456789abcdef@thread.tacv2"
CHAT = "19:fake_chat_0001@thread.v2"
MSG = "1700000000000"
READ_SCOPES = ["Team.ReadBasic.All", "Channel.ReadBasic.All", "ChannelMessage.Read.All", "Chat.Read"]
SEND_SCOPES = ["ChannelMessage.Send", "ChatMessage.Send"]
B = "https://graph.microsoft.com/v1.0"


def jr(obj, status=200, headers=None):
    return (status, headers or {}, json.dumps(obj).encode())


def gerr(status, message="boom", code=None, rid=None, headers=None):
    e = {"code": code or "Error", "message": message}
    if rid:
        e["innerError"] = {"request-id": rid, "date": "2026-12-13T00:00:00"}
    return jr({"error": e}, status, headers)


def msg(i="1", html=None, text="hello", frm="Alex Doe", **kw):
    m = {"id": MSG + i, "messageType": "message", "createdDateTime": "2026-12-01T10:00:00Z",
         "lastModifiedDateTime": "2026-12-01T10:00:00Z", "deletedDateTime": None,
         "from": {"user": {"id": "u-" + i, "displayName": frm}},
         "body": {"contentType": "html" if html is not None else "text", "content": html if html is not None else text},
         "attachments": [], "mentions": [], "reactions": []}
    m.update(kw)
    return m


class FakeTransport:
    """Pops queued responses (tuples or Exceptions). calls[] records method, url, headers, parsed body."""

    def __init__(self, responses=()):
        self.responses, self.calls = list(responses), []

    def __call__(self, method, url, headers, timeout, max_bytes, body=None):
        self.calls.append({"method": method, "url": url, "headers": dict(headers),
                           "body": json.loads(body.decode()) if body else None, "max_bytes": max_bytes})
        r = self.responses.pop(0)
        if isinstance(r, Exception):
            raise r
        return r

    @property
    def last(self):
        return self.calls[-1]


class Provider:
    """Token provider that records calls; refresh=True returns a different token."""

    def __init__(self):
        self.calls = []

    def __call__(self, refresh=False):
        self.calls.append(refresh)
        return TOKEN2 if refresh else TOKEN


class Clock:
    def __init__(self, t=1_800_000_000.0):
        self.t = t

    def __call__(self):
        return self.t


def make(responses=(), scopes=None, enabled=True, writes=False, approver=None, provider=None, **cfg):
    """Return (teams, transport, sleeps, provider)."""
    tr = FakeTransport(responses)
    sleeps = []
    prov = provider or Provider()
    clock = cfg.pop("clock", None) or Clock()
    cfg.setdefault("max_retries", 3)
    config = TeamsConfig(enabled=enabled, writes_enabled=writes, token_provider=prov,
                         granted_scopes=READ_SCOPES + SEND_SCOPES if scopes is None else scopes,
                         approver=approver, **cfg)
    teams = create_teams(config, transport=tr, sleep=sleeps.append, rand=lambda: 0.0, clock=clock)
    return teams, tr, sleeps, prov
