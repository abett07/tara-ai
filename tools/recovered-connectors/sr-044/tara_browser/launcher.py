"""Start a local Chromium/Chrome with a DEDICATED profile and read its DevTools endpoint.

The browser gets a minimal environment (no T.A.R.A. tokens), a private random debugging port bound to
127.0.0.1, sync/telemetry-ish features switched off, and a profile directory that must not be an everyday
browser profile. The runner/which/sleep are injectable so tests never start a process."""
import os
import shutil
import subprocess
import time

from .errors import LauncherError

_CANDIDATES = ("google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "chrome")
_FORBIDDEN_PROFILE_PARTS = (
    ".config/google-chrome", ".config/chromium", "google/chrome/user data", "library/application support/google/chrome",
    "library/application support/chromium", "snap/chromium", "microsoft/edge", ".config/microsoft-edge",
    "bravesoftware", ".mozilla")
_ENV_KEEP = ("PATH", "HOME", "DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "LANG", "TMPDIR")


def check_profile_dir(path):
    norm = os.path.abspath(os.path.expanduser(path)).replace("\\", "/").lower()
    if any(p in norm + "/" for p in _FORBIDDEN_PROFILE_PARTS):
        raise LauncherError("refusing to use an everyday browser profile; use a dedicated T.A.R.A. profile directory")
    return os.path.abspath(os.path.expanduser(path))


def build_args(config, profile):
    args = ["--remote-debugging-port=0", "--remote-debugging-address=127.0.0.1", "--user-data-dir=" + profile,
            "--no-first-run", "--no-default-browser-check", "--disable-sync", "--disable-extensions",
            "--disable-background-networking", "--disable-component-update", "--disable-default-apps",
            "--disable-breakpad", "--disable-features=Translate,MediaRouter,AutofillServerCommunication",
            "--password-store=basic", "--use-mock-keychain", "--disable-save-password-bubble",
            "--metrics-recording-only", "--no-pings"]
    if config.headless:
        args.append("--headless=new")
    if config.no_sandbox:
        args.append("--no-sandbox")       # only for containers/root; off by default
    args.append("about:blank")
    return args


class BrowserLauncher:
    def __init__(self, config, runner=subprocess.Popen, which=shutil.which, sleep=time.sleep,
                 clock=time.monotonic, environ=None):
        self.cfg, self.runner, self.which, self.sleep, self.clock = config, runner, which, sleep, clock
        self.environ = os.environ if environ is None else environ
        self.proc = None

    def find_binary(self):
        if self.cfg.chrome_path:
            if not os.path.isfile(self.cfg.chrome_path):
                raise LauncherError("configured chrome_path does not exist")
            return self.cfg.chrome_path
        for name in _CANDIDATES:
            p = self.which(name)
            if p:
                return p
        raise LauncherError("no Chrome/Chromium binary found")

    def start(self, timeout=20.0):
        """Returns the browser websocket URL (ws://127.0.0.1:PORT/devtools/browser/ID)."""
        profile = check_profile_dir(self.cfg.profile_dir)
        os.makedirs(profile, mode=0o700, exist_ok=True)
        os.chmod(profile, 0o700)
        port_file = os.path.join(profile, "DevToolsActivePort")
        try:
            os.remove(port_file)
        except FileNotFoundError:
            pass
        env = {k: self.environ[k] for k in _ENV_KEEP if k in self.environ}
        self.proc = self.runner([self.find_binary()] + build_args(self.cfg, profile), env=env,
                                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        deadline = self.clock() + timeout
        while self.clock() < deadline:
            if self.proc.poll() is not None:
                raise LauncherError("browser exited during start-up")
            try:
                with open(port_file) as f:
                    lines = f.read().split("\n")
            except OSError:
                lines = []
            if len(lines) >= 2 and lines[0].strip().isdigit() and lines[1].startswith("/devtools/browser/"):
                return "ws://127.0.0.1:%d%s" % (int(lines[0]), lines[1].strip())
            self.sleep(0.1)
        self.stop()
        raise LauncherError("timed out waiting for the browser's DevTools endpoint")

    def stop(self):
        p, self.proc = self.proc, None
        if p is None:
            return
        try:
            p.terminate()
            p.wait(timeout=5)
        except Exception:
            try:
                p.kill()
            except Exception:
                pass
