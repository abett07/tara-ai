"""Shared test fixtures: scripted transport, fake workspace router, fake tokens. No network anywhere."""
import json
import os
import sys
from urllib.parse import parse_qsl, urlsplit

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_slack import create_slack_tools  # noqa: E402

TOKEN = "xoxb-FAKE-TEST-TOKEN-0000"
CH = "C0123456789"          # allow-listed channel used by most tests
OTHER = "C0999999999"       # exists but is NOT on the allow-list
READ_SCOPES = "channels:history,channels:read,users:read"


def ok(obj=None, headers=None):
    d = {"ok": True}
    d.update(obj or {})
    return (200, headers or {}, json.dumps(d).encode())


def fail(code, headers=None, status=200, **extra):
    d = {"ok": False, "error": code}
    d.update(extra)
    return (status, headers or {}, json.dumps(d).encode())


def raw(status, body=b"", headers=None):
    return (status, headers or {}, body)


class FakeTransport:
    """Scripted transport: pops responses in order (Exception instances are raised) or calls fn(method, url, headers)."""
    def __init__(self, responses):
        self.responses, self.calls = responses, []

    def __call__(self, method, url, headers, timeout, max_bytes):
        self.calls.append({"method": method, "url": url, "headers": headers, "max_bytes": max_bytes})
        if callable(self.responses):
            return self.responses(method, url, headers)
        r = self.responses.pop(0)
        if isinstance(r, Exception):
            raise r
        return r

    def api(self, i=-1):
        return urlsplit(self.calls[i]["url"]).path[5:]

    def q(self, i=-1):
        return dict(parse_qsl(urlsplit(self.calls[i]["url"]).query, keep_blank_values=True))

    def apis(self):
        return [urlsplit(c["url"]).path[5:] for c in self.calls]


class Router(FakeTransport):
    """Fake workspace: routes = {api_method: response | [responses] | callable(params) -> response}."""
    def __init__(self, routes):
        self.routes = routes
        FakeTransport.__init__(self, self._route)

    def _route(self, method, url, headers):
        name, params = urlsplit(url).path[5:], dict(parse_qsl(urlsplit(url).query))
        r = self.routes.get(name)
        if r is None:
            return fail("unknown_method")
        if callable(r):
            return r(params)
        if isinstance(r, list):
            return r.pop(0) if len(r) > 1 else r[0]
        return r


class Provider:
    def __init__(self, tokens=(TOKEN, "xoxb-FAKE-REFRESHED-1111")):
        self.tokens, self.calls = list(tokens), []

    def __call__(self, refresh=False):
        self.calls.append(refresh)
        return self.tokens[1] if refresh and len(self.tokens) > 1 else self.tokens[0]


class Clock:
    def __init__(self, t=1_700_000_000.0):
        self.t = t

    def __call__(self):
        return self.t


def make(responses, provider=None, sleeps=None, allowed=(CH,), **kw):
    """Build tools over a FakeTransport (list/callable) or Router. Returns (tools, transport, sleeps)."""
    tr = responses if isinstance(responses, FakeTransport) else FakeTransport(responses)
    sleeps = [] if sleeps is None else sleeps
    kw.setdefault("rand", lambda: 0.0)
    tools = create_slack_tools(provider or Provider(), allowed_channels=allowed, transport=tr,
                               sleep=sleeps.append, **kw)
    return tools, tr, sleeps


def msg(ts="1700000000.000100", text="hello", user="U0000001", **kw):
    d = {"type": "message", "ts": ts, "text": text, "user": user}
    d.update(kw)
    return d


def user_obj(uid="U0000001", name="alice", real="Alice A", display="", email="alice@example.com"):
    return {"id": uid, "name": name, "real_name": real, "is_bot": False, "deleted": False,
            "profile": {"display_name": display, "real_name": real, "email": email}}
