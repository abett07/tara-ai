import base64
import unittest

from tara_browser import BrowserConfig
from tara_browser.cdp import ALLOWED_METHODS, CDPClient, CDPDriver
from tara_browser.errors import (CDPError, CDPTimeout, EvalError, MethodNotAllowed, NavigationError, TabNotFound,
                                 TooLarge)

from .helpers import FakeWS, scripted

SESSION = {"Target.attachToTarget": {"sessionId": "S1"}, "Page.enable": {}}


def driver(results, events=None, **cfg):
    r = dict(SESSION)
    r.update(results)
    ws = FakeWS(scripted(r, events))
    return CDPDriver(CDPClient(ws, timeout=1), BrowserConfig(enabled=True, **cfg)), ws


class TestClient(unittest.TestCase):
    def test_allow_list_blocks_cookie_and_other_methods_before_sending(self):
        ws = FakeWS()
        c = CDPClient(ws)
        for m in ("Network.getCookies", "Network.getAllCookies", "Storage.getCookies", "Network.setCookie",
                  "Browser.grantPermissions", "Fetch.enable", "Page.setDownloadBehavior", "Runtime.callFunctionOn",
                  "Page.printToPDF", "DOM.getDocument", "Emulation.setGeolocationOverride", "Network.getResponseBody"):
            with self.assertRaises(MethodNotAllowed):
                c.send(m)
        self.assertEqual(ws.sent, [])
        self.assertFalse([m for m in ALLOWED_METHODS if "ookie" in m or "Storage" in m or "Network" in m])

    def test_request_response_and_ids(self):
        ws = FakeWS(scripted({"Target.getTargets": {"targetInfos": []}}))
        c = CDPClient(ws)
        self.assertEqual(c.send("Target.getTargets"), {"targetInfos": []})
        c.send("Target.getTargets")
        self.assertEqual([m["id"] for m in ws.sent], [1, 2])

    def test_events_and_unrelated_ids_are_skipped_but_events_kept(self):
        ws = FakeWS(lambda m: [{"method": "Page.loadEventFired", "sessionId": "S"}, {"id": 99, "result": {}}, "not json",
                               [1], {"id": m["id"], "result": {"ok": 1}}])
        c = CDPClient(ws)
        self.assertEqual(c.send("Target.getTargets"), {"ok": 1})
        self.assertTrue(c.wait_event("Page.loadEventFired", "S", 0.1))
        self.assertFalse(c.wait_event("Page.loadEventFired", "S", 0.1))

    def test_error_is_redacted_and_typed(self):
        ws = FakeWS(lambda m: [{"id": m["id"], "error": {"message": "bad token=abc123secret at https://x.example/p?sid=9"}}])
        with self.assertRaises(CDPError) as cm:
            CDPClient(ws).send("Target.getTargets")
        self.assertNotIn("abc123secret", str(cm.exception))
        self.assertNotIn("sid=9", str(cm.exception))

    def test_timeout_is_uncertain(self):
        with self.assertRaises(CDPTimeout) as cm:
            CDPClient(FakeWS(), timeout=0.05).send("Target.getTargets")
        self.assertTrue(cm.exception.uncertain)
        self.assertTrue(CDPError("x").uncertain is False)


class TestDriver(unittest.TestCase):
    def test_setup_denies_downloads_by_default(self):
        d, ws = driver({"Browser.setDownloadBehavior": {}})
        d.setup()
        self.assertEqual(ws.sent[0]["params"], {"behavior": "deny"})

    def test_downloads_allowed_only_with_flag_and_dir(self):
        d, ws = driver({"Browser.setDownloadBehavior": {}}, allow_downloads=True)
        d.setup()
        self.assertEqual(ws.sent[0]["params"], {"behavior": "deny"})
        d, ws = driver({"Browser.setDownloadBehavior": {}}, allow_downloads=True, download_dir="/tmp/dl")
        d.setup()
        self.assertEqual(ws.sent[0]["params"]["behavior"], "allow")

    def test_list_tabs_only_pages(self):
        d, _ = driver({"Target.getTargets": {"targetInfos": [
            {"targetId": "a", "type": "page", "url": "https://alpha.example/", "title": "A"},
            {"targetId": "b", "type": "service_worker", "url": "x"}, {"targetId": "c", "type": "iframe"}]}})
        self.assertEqual(d.list_tabs(), [{"id": "a", "url": "https://alpha.example/", "title": "A"}])

    def test_new_close_activate(self):
        d, ws = driver({"Target.createTarget": {"targetId": "t9"}, "Target.closeTarget": {}, "Target.activateTarget": {}})
        self.assertEqual(d.new_tab(), "t9")
        self.assertEqual(ws.sent[0]["params"], {"url": "about:blank"})
        d.activate_tab("t9")
        d.close_tab("t9")
        self.assertEqual(ws.methods()[-2:], ["Target.activateTarget", "Target.closeTarget"])

    def test_session_cached_and_unknown_tab(self):
        d, ws = driver({"Input.insertText": {}})
        d.insert_text("t1", "hi")
        d.insert_text("t1", "yo")
        self.assertEqual(ws.methods().count("Target.attachToTarget"), 1)
        self.assertEqual(ws.sent[-1]["sessionId"], "S1")
        d2, _ = driver({"Target.attachToTarget": {"__error__": "No target with given id"}})
        with self.assertRaises(TabNotFound):
            d2.insert_text("zz", "x")

    def test_evaluate_uses_isolated_world(self):
        d, ws = driver({"Page.getFrameTree": {"frameTree": {"frame": {"id": "F1"}}},
                        "Page.createIsolatedWorld": {"executionContextId": 7},
                        "Runtime.evaluate": {"result": {"value": {"a": 1}}}})
        self.assertEqual(d.evaluate("t1", "1+1"), {"a": 1})
        ev = [m for m in ws.sent if m["method"] == "Runtime.evaluate"][0]
        self.assertEqual(ev["params"]["contextId"], 7)
        self.assertTrue(ev["params"]["returnByValue"])
        self.assertFalse(ev["params"]["awaitPromise"])
        iso = [m for m in ws.sent if m["method"] == "Page.createIsolatedWorld"][0]
        self.assertEqual(iso["params"]["frameId"], "F1")

    def test_evaluate_exception_is_generic(self):
        d, _ = driver({"Page.getFrameTree": {"frameTree": {"frame": {"id": "F"}}},
                       "Page.createIsolatedWorld": {"executionContextId": 1},
                       "Runtime.evaluate": {"exceptionDetails": {"text": "secret=hunter2 leaked"}}})
        with self.assertRaises(EvalError) as cm:
            d.evaluate("t1", "x")
        self.assertNotIn("hunter2", str(cm.exception))

    def test_navigate_waits_for_load_and_reports_errors(self):
        d, ws = driver({"Page.navigate": {"frameId": "F"}},
                       events={"Page.navigate": [{"method": "Page.loadEventFired", "sessionId": "S1"}]})
        d.navigate("t1", "https://alpha.example/", 1)
        self.assertEqual(ws.sent[-1]["params"], {"url": "https://alpha.example/"})
        d, _ = driver({"Page.navigate": {"errorText": "net::ERR_NAME_NOT_RESOLVED"}})
        with self.assertRaises(NavigationError):
            d.navigate("t1", "https://nope.example/", 1)

    def test_navigate_without_load_event_is_soft(self):
        d, _ = driver({"Page.navigate": {"frameId": "F"}})
        d.navigate("t1", "https://alpha.example/", 0.05)

    def test_mouse_click_sequence(self):
        d, ws = driver({"Input.dispatchMouseEvent": {}})
        d.mouse_click("t1", 10, 20.5)
        ev = [m["params"] for m in ws.sent if m["method"] == "Input.dispatchMouseEvent"]
        self.assertEqual([e["type"] for e in ev], ["mouseMoved", "mousePressed", "mouseReleased"])
        self.assertEqual((ev[1]["x"], ev[1]["y"], ev[1]["button"], ev[1]["clickCount"]), (10.0, 20.5, "left", 1))

    def test_screenshot_decodes_and_caps(self):
        d, _ = driver({"Page.captureScreenshot": {"data": base64.b64encode(b"PNGDATA").decode()}})
        self.assertEqual(d.screenshot("t1"), b"PNGDATA")
        d, _ = driver({"Page.captureScreenshot": {"data": "A" * 20000}}, max_screenshot_bytes=1024)
        with self.assertRaises(TooLarge):
            d.screenshot("t1")
        d, _ = driver({"Page.captureScreenshot": {}})
        with self.assertRaises(TooLarge):
            d.screenshot("t1")


if __name__ == "__main__":
    unittest.main()
