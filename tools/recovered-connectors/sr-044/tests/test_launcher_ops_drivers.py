import os
import stat
import tempfile
import unittest

from tara_browser import BrowserConfig, BrowserLauncher, BrowserTools, PageOps, PlaywrightDriver, launch
from tara_browser.cdp import CDPDriver
from tara_browser.errors import (EvalError, FeatureDisabled, LauncherError, NavigationError, TabNotFound, TooLarge, WebSocketError)
from tara_browser.launcher import build_args, check_profile_dir
from tara_browser.ops import valid_path

from .helpers import FakeOps, el, make


class FakeProc:
    def __init__(self, exit_code=None, terminate_fails=False):
        self.exit_code, self.terminated, self.killed, self.terminate_fails = exit_code, False, False, terminate_fails

    def poll(self):
        return self.exit_code

    def terminate(self):
        self.terminated = True

    def wait(self, timeout=None):
        if self.terminate_fails:
            raise TimeoutError()

    def kill(self):
        self.killed = True


class Env:
    """Fake clock + sleep that can drop the DevToolsActivePort file after N sleeps."""

    def __init__(self, profile, write_after=2, content="9333\n/devtools/browser/abc-123\n"):
        self.t, self.n, self.profile, self.write_after, self.content = 0.0, 0, profile, write_after, content

    def clock(self):
        return self.t

    def sleep(self, s):
        self.t += max(s, 1.0)
        self.n += 1
        if self.write_after is not None and self.n >= self.write_after:
            with open(os.path.join(self.profile, "DevToolsActivePort"), "w") as f:
                f.write(self.content)


def launcher(cfg, env, proc=None, environ=None, found="/usr/bin/chromium"):
    seen = {}

    def runner(args, **kw):
        seen["args"], seen["kw"] = args, kw
        return proc or FakeProc()
    return BrowserLauncher(cfg, runner=runner, which=lambda n: found if n == "chromium" else None, sleep=env.sleep,
                           clock=env.clock, environ=environ or {}), seen


class TestLauncher(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp()
        self.profile = os.path.join(self.d, "profile")
        self.cfg = BrowserConfig(enabled=True, profile_dir=self.profile)

    def test_starts_with_private_profile_and_reads_endpoint(self):
        env = Env(self.profile)
        L, seen = launcher(self.cfg, env, environ={"PATH": "/bin", "HOME": "/h", "TARA_TOKEN": "FAKE-TOKEN-1234", "OPENAI_API_KEY": "FAKE"})
        url = L.start()
        self.assertEqual(url, "ws://127.0.0.1:9333/devtools/browser/abc-123")
        self.assertEqual(stat.S_IMODE(os.stat(self.profile).st_mode), 0o700)
        a = seen["args"]
        self.assertEqual(a[0], "/usr/bin/chromium")
        for flag in ("--remote-debugging-port=0", "--remote-debugging-address=127.0.0.1", "--user-data-dir=" + self.profile,
                     "--disable-sync", "--disable-extensions", "--headless=new", "--no-first-run", "--disable-save-password-bubble"):
            self.assertIn(flag, a)
        self.assertNotIn("--no-sandbox", a)
        self.assertEqual(seen["kw"]["env"], {"PATH": "/bin", "HOME": "/h"})           # no tokens leak into the browser
        self.assertEqual(a[-1], "about:blank")

    def test_flags_follow_config(self):
        a = build_args(BrowserConfig(headless=False, no_sandbox=True, profile_dir="/x"), "/x")
        self.assertNotIn("--headless=new", a)
        self.assertIn("--no-sandbox", a)

    def test_stale_port_file_is_ignored(self):
        os.makedirs(self.profile)
        with open(os.path.join(self.profile, "DevToolsActivePort"), "w") as f:
            f.write("1111\n/devtools/browser/old\n")
        env = Env(self.profile, write_after=2, content="2222\n/devtools/browser/new\n")
        L, _ = launcher(self.cfg, env)
        self.assertEqual(L.start(), "ws://127.0.0.1:2222/devtools/browser/new")

    def test_everyday_profiles_refused(self):
        for p in ("~/.config/google-chrome", "~/.config/chromium/Default", "/Users/a/Library/Application Support/Google/Chrome",
                  "C:/Users/a/AppData/Local/Google/Chrome/User Data", "~/snap/chromium/common", "~/.mozilla/firefox", "~/.config/microsoft-edge"):
            with self.assertRaises(LauncherError, msg=p):
                check_profile_dir(p)
        self.assertTrue(check_profile_dir("~/.local/share/tara/browser-profile").endswith("tara/browser-profile"))
        env = Env(self.profile)
        L, seen = launcher(BrowserConfig(enabled=True, profile_dir="~/.config/google-chrome"), env)
        with self.assertRaises(LauncherError):
            L.start()
        self.assertNotIn("args", seen)

    def test_binary_lookup(self):
        env = Env(self.profile)
        L, _ = launcher(self.cfg, env, found=None)
        with self.assertRaises(LauncherError):
            L.start()
        L, _ = launcher(BrowserConfig(profile_dir=self.profile, chrome_path="/nonexistent/chrome"), env)
        with self.assertRaises(LauncherError):
            L.find_binary()

    def test_early_exit_and_timeout_stop_the_process(self):
        env = Env(self.profile, write_after=None)
        L, _ = launcher(self.cfg, env, proc=FakeProc(exit_code=1))
        with self.assertRaises(LauncherError):
            L.start()
        proc = FakeProc()
        L, _ = launcher(self.cfg, Env(self.profile, write_after=None), proc=proc)
        with self.assertRaises(LauncherError):
            L.start(timeout=3)
        self.assertTrue(proc.terminated)

    def test_garbage_port_file_keeps_waiting(self):
        L, _ = launcher(self.cfg, Env(self.profile, content="abc\nnot-a-path\n"))
        with self.assertRaises(LauncherError):
            L.start(timeout=5)

    def test_stop_terminates_then_kills(self):
        p = FakeProc(terminate_fails=True)
        L, _ = launcher(self.cfg, Env(self.profile), proc=p)
        L.start()
        L.stop()
        self.assertTrue(p.terminated and p.killed)
        L.stop()


class EvalDriver:
    def __init__(self, result):
        self.result, self.exprs = result, []

    def evaluate(self, tab, expr):
        self.exprs.append(expr)
        return self.result


class TestPageOps(unittest.TestCase):
    def test_path_validation(self):
        for ok in ("body:2>a:1", "body:2>div:10>custom-el:3>input:1"):
            self.assertTrue(valid_path(ok), ok)
        for bad in ("", "BODY:1", "body:2'+alert(1)+'", "body:2>", "body:a", "body:2;x", "body:2>a:1\n", None, 5, "a:1>" * 70, "body:" + "9" * 6):
            self.assertFalse(valid_path(bad), repr(bad))

    def test_bad_paths_never_reach_the_browser(self):
        d = EvalDriver({})
        ops = PageOps(d)
        for call in (ops.resolve, lambda t, p: ops.focus(t, p, True), ops.submit):
            with self.assertRaises(EvalError):
                call("t", "x');alert(1);('")
        self.assertEqual(d.exprs, [])

    def test_scripts_are_fixed_templates_with_json_encoded_args(self):
        d = EvalDriver({"url": "u", "title": "t", "text": "x", "elements": [], "more": False})
        ops = PageOps(d)
        ops.read_text("t", 100)
        ops.snapshot("t", 7)
        d.result = None
        ops.resolve("t", "body:2>a:1")
        ops.focus("t", "body:2>input:2", True)
        ops.focus("t", "body:2>input:2", False)
        ops.submit("t", "body:2>button:3")
        for e in d.exprs:
            self.assertTrue(e.startswith("(function(){") and e.endswith("})()"))
            for banned in ("document.cookie", "localStorage", "sessionStorage", "fetch(", "XMLHttpRequest", "eval(",
                           "new Function", "innerHTML", "indexedDB", "navigator.", "WebSocket", "import("):
                self.assertNotIn(banned, e)
        self.assertIn('byPath("body:2>a:1")', d.exprs[2])
        self.assertIn("slice(0,1200)", d.exprs[0])
        self.assertIn("out.length>=7", d.exprs[1])

    def test_unexpected_results_are_rejected(self):
        ops = PageOps(EvalDriver("a string"))
        with self.assertRaises(EvalError):
            ops.read_text("t", 10)
        with self.assertRaises(EvalError):
            PageOps(EvalDriver({"nope": 1})).snapshot("t", 10)
        with self.assertRaises(EvalError):
            PageOps(EvalDriver({"nope": 1})).read_text("t", 10)
        self.assertIsNone(PageOps(EvalDriver(None)).resolve("t", "body:2>a:1"))
        self.assertFalse(PageOps(EvalDriver(None)).focus("t", "body:2>a:1", True))
        self.assertTrue(PageOps(EvalDriver(True)).submit("t", "body:2>a:1"))


class FakePW:
    def __init__(self, url="https://alpha.example/"):
        self.url, self.closed, self.log = url, False, []
        self.mouse, self.keyboard = self, self
        self.png = b"PNG"

    def is_closed(self):
        return self.closed

    def close(self):
        self.closed = True

    def bring_to_front(self):
        self.log.append("front")

    def goto(self, url, timeout, wait_until):
        self.log.append(("goto", url, timeout, wait_until))
        if "boom" in url:
            raise RuntimeError("net::ERR secret=abc")
        self.url = url

    def evaluate(self, expr):
        if "boom" in expr:
            raise RuntimeError("secret")
        return {"ok": True}

    def click(self, x, y):
        self.log.append(("click", x, y))

    def insert_text(self, text):
        self.log.append(("text", text))

    def screenshot(self, type):
        return self.png


class FakeContext:
    def __init__(self):
        self.pages, self.closed = [FakePW()], False

    def new_page(self):
        p = FakePW("about:blank")
        self.pages.append(p)
        return p

    def close(self):
        self.closed = True


class TestPlaywrightDriver(unittest.TestCase):
    def setUp(self):
        self.ctx = FakeContext()
        self.d = PlaywrightDriver(self.ctx, BrowserConfig(max_screenshot_bytes=1024))

    def test_tabs_have_stable_ids(self):
        a = self.d.list_tabs()
        self.assertEqual(a, self.d.list_tabs())
        t = self.d.new_tab()
        self.assertEqual([x["id"] for x in self.d.list_tabs()], [a[0]["id"], t])
        self.ctx.pages[0].closed = True
        self.assertEqual([x["id"] for x in self.d.list_tabs()], [t])
        with self.assertRaises(TabNotFound):
            self.d.evaluate(a[0]["id"], "1")

    def test_actions(self):
        t = self.d.list_tabs()[0]["id"]
        p = self.ctx.pages[0]
        self.d.navigate(t, "https://alpha.example/x", 12)
        self.d.mouse_click(t, 1, 2)
        self.d.insert_text(t, "hi")
        self.d.activate_tab(t)
        self.assertEqual(p.log, [("goto", "https://alpha.example/x", 12000, "load"), ("click", 1.0, 2.0), ("text", "hi"), "front"])
        self.assertEqual(self.d.evaluate(t, "1"), {"ok": True})
        self.assertEqual(self.d.screenshot(t), b"PNG")
        p.png = b"x" * 2000
        with self.assertRaises(TooLarge):
            self.d.screenshot(t)

    def test_errors_are_generic(self):
        t = self.d.list_tabs()[0]["id"]
        with self.assertRaises(NavigationError) as cm:
            self.d.navigate(t, "https://alpha.example/boom", 5)
        self.assertNotIn("abc", str(cm.exception))
        with self.assertRaises(EvalError):
            self.d.evaluate(t, "boom")

    def test_close_and_setup(self):
        self.d.setup()
        t = self.d.new_tab()
        self.d.close_tab(t)
        self.assertEqual(len(self.d.list_tabs()), 1)
        self.d.close()
        self.assertTrue(self.ctx.closed)

    def test_tools_work_on_top_of_it(self):
        cfg = BrowserConfig(enabled=True, allowed_domains=["alpha.example"], screenshot_dir=tempfile.mkdtemp())
        ops = FakeOps(self.d)
        t = BrowserTools(cfg, self.d, ops=ops)
        ops.read_text = lambda tab, n: {"url": self.ctx.pages[0].url, "title": "T", "text": "body text"}
        self.assertEqual(t.open_url("https://alpha.example/a")["tab_id"], self.d.list_tabs()[0]["id"])
        self.assertEqual(t.read_page()["text"], "body text")
        self.assertTrue(os.path.exists(t.screenshot()["path"]))


class FakeLauncher:
    def __init__(self, fail=False):
        self.started, self.stopped = 0, 0

    def start(self):
        self.started += 1
        return "ws://127.0.0.1:1/devtools/browser/x"

    def stop(self):
        self.stopped += 1


class TestSession(unittest.TestCase):
    def test_disabled_never_starts_a_browser(self):
        L = FakeLauncher()
        with self.assertRaises(FeatureDisabled):
            launch(BrowserConfig(), launcher=L)
        self.assertEqual(L.started, 0)

    def test_launch_wires_cdp_driver_and_close_stops_everything(self):
        from .helpers import FakeWS
        ws, L, got = FakeWS(), FakeLauncher(), {}

        def connect(url, timeout, max_message):
            got.update(url=url, timeout=timeout, max_message=max_message)
            return ws
        s = launch(BrowserConfig(enabled=True, cdp_timeout=7), launcher=L, connect=connect)
        self.assertIsInstance(s.tools.driver, CDPDriver)
        self.assertEqual((got["timeout"], L.started), (7, 1))
        s.close()
        self.assertTrue(ws.closed)
        self.assertEqual(L.stopped, 1)

    def test_connect_failure_stops_the_browser(self):
        L = FakeLauncher()

        def connect(*a, **k):
            raise WebSocketError("no")
        with self.assertRaises(WebSocketError):
            launch(BrowserConfig(enabled=True), launcher=L, connect=connect)
        self.assertEqual(L.stopped, 1)


if __name__ == "__main__":
    unittest.main()
