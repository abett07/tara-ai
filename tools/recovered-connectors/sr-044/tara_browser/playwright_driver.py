"""Optional adapter for an already-created Playwright BrowserContext (sync API). Playwright is NOT a
dependency: the caller creates the context (persistent, dedicated profile, accept_downloads=False) and
passes it in, so tests use fakes. Weaker than CDPDriver in one way: page.evaluate runs in the page's
main world, so hostile page JavaScript could in principle tamper with element descriptions."""
from .cdp import Driver
from .errors import EvalError, NavigationError, TabNotFound, TooLarge


class PlaywrightDriver(Driver):
    def __init__(self, context, config):
        self.ctx, self.cfg, self._ids, self._n = context, config, {}, 0

    def setup(self):
        pass       # downloads are denied by creating the context with accept_downloads=False

    def _id_of(self, page):
        for k, p in self._ids.items():
            if p is page:
                return k
        self._n += 1
        k = "pw%d" % self._n
        self._ids[k] = page
        return k

    def _page(self, tab):
        p = self._ids.get(tab)
        if p is None or (hasattr(p, "is_closed") and p.is_closed()):
            raise TabNotFound("tab not found")
        return p

    def list_tabs(self):
        out = []
        for p in list(self.ctx.pages):
            if hasattr(p, "is_closed") and p.is_closed():
                continue
            out.append({"id": self._id_of(p), "url": p.url or "", "title": ""})
        return out

    def new_tab(self):
        return self._id_of(self.ctx.new_page())

    def close_tab(self, tab):
        self._page(tab).close()
        self._ids.pop(tab, None)

    def activate_tab(self, tab):
        self._page(tab).bring_to_front()

    def navigate(self, tab, url, timeout):
        try:
            self._page(tab).goto(url, timeout=int(timeout * 1000), wait_until="load")
        except TabNotFound:
            raise
        except Exception as e:
            raise NavigationError("navigation failed: %s" % type(e).__name__) from None

    def evaluate(self, tab, expression):
        try:
            return self._page(tab).evaluate(expression)
        except TabNotFound:
            raise
        except Exception:
            raise EvalError("page script failed") from None

    def mouse_click(self, tab, x, y):
        self._page(tab).mouse.click(float(x), float(y))

    def insert_text(self, tab, text):
        self._page(tab).keyboard.insert_text(text)

    def screenshot(self, tab):
        data = self._page(tab).screenshot(type="png")
        if len(data) > self.cfg.max_screenshot_bytes:
            raise TooLarge("screenshot larger than the cap")
        return data

    def close(self):
        try:
            self.ctx.close()
        except Exception:
            pass
