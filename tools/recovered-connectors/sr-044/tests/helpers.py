"""Test helpers: fake socket, fake CDP websocket, fake driver and fake page ops. Nothing touches a browser,
a network or a real site. All hosts are example domains and all tokens are FAKE."""
import collections
import json
import socket

from tara_browser import ApprovalGate, BrowserConfig, BrowserTools
from tara_browser.cdp import Driver
from tara_browser.ws import accept_key

A = "alpha.example"
B = "beta.example"


class Clock:
    def __init__(self, t=1000000.0):
        self.t = t

    def __call__(self):
        return self.t


class FakeSock:
    def __init__(self, incoming=b"", on_send=None, eof=False):
        self.inbuf, self.sent, self.on_send, self.eof = bytearray(incoming), bytearray(), on_send, eof
        self.closed, self.timeout = False, None

    def settimeout(self, t):
        self.timeout = t

    def sendall(self, b):
        self.sent += b
        if self.on_send:
            self.on_send(self, bytes(b))

    def recv(self, n):
        if not self.inbuf:
            if self.eof:
                return b""
            raise socket.timeout()
        out = bytes(self.inbuf[:n])
        del self.inbuf[:n]
        return out

    def close(self):
        self.closed = True


def handshake_server(status="101 Switching Protocols", bad_accept=False):
    def on_send(sock, data):
        if data.startswith(b"GET "):
            key = [ln.split(b": ")[1] for ln in data.split(b"\r\n") if ln.lower().startswith(b"sec-websocket-key")][0]
            acc = "bogus" if bad_accept else accept_key(key.decode())
            sock.inbuf += ("HTTP/1.1 %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: %s\r\n\r\n"
                           % (status, acc)).encode()
    return on_send


class FakeWS:
    """handler(msg_dict) -> list of dicts/strings to queue as incoming messages."""

    def __init__(self, handler=None):
        self.handler, self.sent, self.q, self.closed = handler or (lambda m: []), [], collections.deque(), False

    def send_text(self, text):
        m = json.loads(text)
        self.sent.append(m)
        for out in self.handler(m) or []:
            self.q.append(out if isinstance(out, str) else json.dumps(out))

    def recv_text(self, timeout=None):
        if self.q:
            return self.q.popleft()
        raise TimeoutError()

    def close(self):
        self.closed = True

    def methods(self):
        return [m["method"] for m in self.sent]


def scripted(results, events=None):
    """results: method -> result dict | callable(msg) | Exception-like dict {'error':...}. Echoes sessionId."""
    def handler(m):
        r = results.get(m["method"], {})
        r = r(m) if callable(r) else r
        out = {"id": m["id"]}
        out["error" if isinstance(r, dict) and "__error__" in r else "result"] = (
            {"message": r["__error__"]} if isinstance(r, dict) and "__error__" in r else r)
        if m.get("sessionId"):
            out["sessionId"] = m["sessionId"]
        return list((events or {}).get(m["method"], [])) + [out]
    return handler


class FakeDriver(Driver):
    def __init__(self, urls=None):
        self.tabs, self.calls, self.n = {}, [], 0
        self.redirects, self.nav_error, self.click_error, self.shot = {}, None, None, b"\x89PNG\r\n\x1a\nFAKE"
        self.setup_calls, self.on_click = 0, None
        for u in urls or ():
            self.new_tab(u)

    def setup(self):
        self.setup_calls += 1

    def list_tabs(self):
        return [{"id": k, "url": v["url"], "title": v["title"]} for k, v in self.tabs.items()]

    def new_tab(self, url="about:blank"):
        self.n += 1
        k = "T%d" % self.n
        self.tabs[k] = {"url": url, "title": "Title " + k}
        self.calls.append(("new_tab",))
        return k

    def close_tab(self, tab):
        self.tabs.pop(tab)
        self.calls.append(("close_tab", tab))

    def activate_tab(self, tab):
        self.calls.append(("activate", tab))

    def navigate(self, tab, url, timeout):
        self.calls.append(("navigate", tab, url))
        if self.nav_error:
            raise self.nav_error
        self.tabs[tab]["url"] = self.redirects.get(url, url)

    def evaluate(self, tab, expression):
        raise AssertionError("tools must go through PageOps")

    def mouse_click(self, tab, x, y):
        self.calls.append(("click", tab, x, y))
        if self.on_click:
            self.on_click(self)
        if self.click_error:
            raise self.click_error

    def insert_text(self, tab, text):
        self.calls.append(("insert_text", tab, text))

    def screenshot(self, tab):
        return self.shot

    def close(self):
        self.calls.append(("close",))

    def names(self):
        return [c[0] for c in self.calls]


def el(tag="button", name="OK", path="body:2>button:1", **kw):
    d = {"path": path, "tag": tag, "type": "", "role": "button" if tag in ("button", "a") else "textbox", "name": name,
         "nameAttr": "", "id": "", "placeholder": "", "autocomplete": "", "inputmode": "", "aria": "", "href": "",
         "disabled": False, "editable": False, "visible": True, "rect": None, "hit": False, "form_fields": None}
    d.update(kw)
    return d


class FakeOps:
    """Simulated page: tests mutate .elements (list of el() dicts) and .text / .title."""

    def __init__(self, driver):
        self.driver, self.elements, self.text, self.title = driver, [], "Hello world", "Page title"
        self.calls, self.focus_ok, self.submit_ok = [], True, True

    def read_text(self, tab, max_chars):
        self.calls.append(("read_text", tab, max_chars))
        return {"url": self.driver.tabs[tab]["url"], "title": self.title, "text": self.text}

    def snapshot(self, tab, max_elements):
        self.calls.append(("snapshot", tab, max_elements))
        return {"url": self.driver.tabs[tab]["url"], "title": self.title, "elements": [dict(e) for e in self.elements],
                "more": False}

    def resolve(self, tab, path):
        for e in self.elements:
            if e["path"] == path:
                d = dict(e)
                d["rect"] = d["rect"] or {"x": 10, "y": 10, "w": 100, "h": 20, "vw": 800, "vh": 600}
                d["hit"] = not e.get("_nohit")
                return d
        return None

    def focus(self, tab, path, clear):
        self.calls.append(("focus", path, clear))
        return self.focus_ok

    def submit(self, tab, path):
        self.calls.append(("submit", path))
        return self.submit_ok


def make(urls=("https://alpha.example/page",), elements=(), cfg_kw=None, **kw):
    """Return (tools, driver, ops, gate, clock). alpha.example and beta.example are allowed."""
    clock = Clock()
    gate = ApprovalGate(clock=clock)
    ck = dict(enabled=True, writes_enabled=True, allowed_domains=[A, B], approver=gate, screenshot_dir=kw.pop("shots", "/tmp/tara_browser_test_shots"))
    ck.update(cfg_kw or {})
    cfg = BrowserConfig(**ck)
    drv = FakeDriver(urls)
    ops = FakeOps(drv)
    ops.elements = list(elements)
    tools = BrowserTools(cfg, drv, ops=ops, clock=clock, sleep=lambda s: None)
    return tools, drv, ops, gate, clock


def approve(gate, draft, action):
    return gate.grant(draft["draft_id"], draft["payload_sha256"], action)
