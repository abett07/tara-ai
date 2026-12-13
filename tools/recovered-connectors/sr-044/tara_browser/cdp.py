"""Chrome DevTools Protocol: a small request/response client and a Driver on top of it.

The client only ever sends methods from an explicit allow-list. Cookie, storage, permission,
network-interception and arbitrary-script-to-model methods are NOT on it, so there is no cookie export."""
import base64
import collections
import json
import time

from .errors import CDPError, CDPTimeout, EvalError, MethodNotAllowed, NavigationError, TabNotFound, TooLarge
from .redact import redact

ALLOWED_METHODS = frozenset([
    "Browser.setDownloadBehavior", "Browser.close",
    "Target.getTargets", "Target.createTarget", "Target.closeTarget", "Target.attachToTarget",
    "Target.activateTarget",
    "Page.enable", "Page.navigate", "Page.getFrameTree", "Page.createIsolatedWorld", "Page.captureScreenshot",
    "Runtime.evaluate",
    "Input.dispatchMouseEvent", "Input.insertText",
])


class Driver:
    """What BrowserTools needs from a browser. CDPDriver and PlaywrightDriver implement it."""

    def setup(self): raise NotImplementedError
    def list_tabs(self): raise NotImplementedError          # [{"id", "url", "title"}] page targets only
    def new_tab(self): raise NotImplementedError            # -> id (opens about:blank)
    def close_tab(self, tab): raise NotImplementedError
    def activate_tab(self, tab): raise NotImplementedError
    def navigate(self, tab, url, timeout): raise NotImplementedError   # raises NavigationError
    def evaluate(self, tab, expression): raise NotImplementedError     # JSON-compatible value
    def mouse_click(self, tab, x, y): raise NotImplementedError
    def insert_text(self, tab, text): raise NotImplementedError
    def screenshot(self, tab): raise NotImplementedError    # PNG bytes
    def close(self): raise NotImplementedError


class CDPClient:
    def __init__(self, ws, timeout=30.0, clock=time.monotonic, max_events=2000):
        self.ws, self.timeout, self.clock = ws, timeout, clock
        self._id, self.events = 0, collections.deque(maxlen=max_events)

    def send(self, method, params=None, session_id=None, timeout=None):
        if method not in ALLOWED_METHODS:
            raise MethodNotAllowed("CDP method is not on the allow-list: %s" % redact(str(method))[:60])
        self._id += 1
        msg = {"id": self._id, "method": method, "params": params or {}}
        if session_id:
            msg["sessionId"] = session_id
        self.ws.send_text(json.dumps(msg))
        deadline = self.clock() + (self.timeout if timeout is None else timeout)
        while True:
            left = deadline - self.clock()
            if left <= 0:
                raise CDPTimeout("CDP call timed out: %s" % method)
            try:
                raw = self.ws.recv_text(left)
            except TimeoutError:
                raise CDPTimeout("CDP call timed out: %s" % method) from None
            try:
                m = json.loads(raw)
            except ValueError:
                continue
            if not isinstance(m, dict):
                continue
            if m.get("id") == self._id:
                if "error" in m:
                    err = m["error"] if isinstance(m["error"], dict) else {}
                    raise CDPError("%s failed: %s" % (method, redact(str(err.get("message", "error")))[:200]))
                return m.get("result") or {}
            if "method" in m:
                self.events.append(m)

    def wait_event(self, name, session_id=None, timeout=None):
        """True if an event with this name (for this session) arrives or is already queued."""
        deadline = self.clock() + (self.timeout if timeout is None else timeout)
        while True:
            for i, e in enumerate(self.events):
                if e.get("method") == name and e.get("sessionId") == session_id:
                    del self.events[i]
                    return True
            left = deadline - self.clock()
            if left <= 0:
                return False
            try:
                raw = self.ws.recv_text(left)
            except TimeoutError:
                return False
            try:
                m = json.loads(raw)
            except ValueError:
                continue
            if isinstance(m, dict) and "method" in m:
                self.events.append(m)

    def drop_events(self, session_id):
        keep = [e for e in self.events if e.get("sessionId") != session_id]
        self.events.clear()
        self.events.extend(keep)

    def close(self):
        self.ws.close()


class CDPDriver(Driver):
    """Browser-level websocket + one flattened session per tab. Scripts run in an ISOLATED world, so page
    JavaScript cannot see or tamper with them (and cannot spoof element descriptions)."""

    def __init__(self, client, config):
        self.c, self.cfg, self._sessions = client, config, {}

    def setup(self):
        if self.cfg.allow_downloads and self.cfg.download_dir:
            self.c.send("Browser.setDownloadBehavior", {"behavior": "allow", "downloadPath": self.cfg.download_dir})
        else:
            self.c.send("Browser.setDownloadBehavior", {"behavior": "deny"})

    def list_tabs(self):
        res = self.c.send("Target.getTargets")
        return [{"id": t.get("targetId"), "url": t.get("url", ""), "title": t.get("title", "")}
                for t in res.get("targetInfos", []) if t.get("type") == "page" and t.get("targetId")]

    def new_tab(self):
        return self.c.send("Target.createTarget", {"url": "about:blank"})["targetId"]

    def close_tab(self, tab):
        self._sessions.pop(tab, None)
        self.c.send("Target.closeTarget", {"targetId": tab})

    def activate_tab(self, tab):
        self.c.send("Target.activateTarget", {"targetId": tab})

    def _session(self, tab):
        sid = self._sessions.get(tab)
        if sid:
            return sid
        try:
            sid = self.c.send("Target.attachToTarget", {"targetId": tab, "flatten": True})["sessionId"]
        except CDPError:
            raise TabNotFound("tab not found") from None
        self._sessions[tab] = sid
        self.c.send("Page.enable", session_id=sid)
        return sid

    def navigate(self, tab, url, timeout):
        sid = self._session(tab)
        self.c.drop_events(sid)
        res = self.c.send("Page.navigate", {"url": url}, session_id=sid, timeout=timeout)
        if res.get("errorText"):
            raise NavigationError("navigation failed: %s" % redact(str(res["errorText"]))[:80])
        self.c.wait_event("Page.loadEventFired", sid, timeout)     # soft: a slow page is read as-is

    def evaluate(self, tab, expression):
        sid = self._session(tab)
        tree = self.c.send("Page.getFrameTree", session_id=sid)
        frame = tree["frameTree"]["frame"]["id"]
        world = self.c.send("Page.createIsolatedWorld", {"frameId": frame, "worldName": "tara_browser"},
                            session_id=sid)
        res = self.c.send("Runtime.evaluate", {"expression": expression, "contextId": world["executionContextId"],
                                               "returnByValue": True, "awaitPromise": False},
                          session_id=sid)
        if res.get("exceptionDetails"):
            raise EvalError("page script failed")
        return (res.get("result") or {}).get("value")

    def mouse_click(self, tab, x, y):
        sid = self._session(tab)
        for typ in ("mouseMoved", "mousePressed", "mouseReleased"):
            p = {"type": typ, "x": float(x), "y": float(y), "button": "none" if typ == "mouseMoved" else "left",
                 "clickCount": 0 if typ == "mouseMoved" else 1}
            self.c.send("Input.dispatchMouseEvent", p, session_id=sid)

    def insert_text(self, tab, text):
        self.c.send("Input.insertText", {"text": text}, session_id=self._session(tab))

    def screenshot(self, tab):
        res = self.c.send("Page.captureScreenshot", {"format": "png"}, session_id=self._session(tab))
        data = res.get("data")
        if not isinstance(data, str) or len(data) > self.cfg.max_screenshot_bytes * 4 // 3 + 8:
            raise TooLarge("screenshot missing or larger than the cap")
        return base64.b64decode(data)

    def close(self):
        try:
            self.c.close()
        except Exception:
            pass
