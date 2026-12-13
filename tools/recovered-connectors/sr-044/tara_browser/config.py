"""Configuration. Everything is off by default; state-changing actions need a second, separate switch."""
import os

DEFAULT_PROFILE_SUBDIR = ".local/share/tara/browser-profile"


class BrowserConfig:
    """enabled / writes_enabled / allow_downloads must be exactly True.

    allowed_domains: hosts the agent may open and read. An entry matches itself and its subdomains.
      Empty = nothing is allowed. Anything else needs draft_navigate + approval.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    profile_dir: a dedicated browser profile used only by T.A.R.A. (never your everyday profile).
    screenshot_dir: screenshots are written here (chmod 600) and only the path is returned.
    allow_private_hosts: localhost / private IP ranges are blocked unless this is True.
    """

    def __init__(self, enabled=False, writes_enabled=False, allowed_domains=(), approver=None,
                 profile_dir=None, screenshot_dir=None, download_dir=None, allow_downloads=False,
                 allow_private_hosts=False, headless=True, no_sandbox=False, chrome_path=None,
                 max_text_chars=20000, max_elements=200, max_tabs=5, max_type_chars=2000,
                 max_url_chars=2048, max_screenshot_bytes=8 * 1024 * 1024,
                 max_ws_message_bytes=16 * 1024 * 1024, cdp_timeout=30.0, nav_timeout=30.0,
                 nav_per_minute=30, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.allow_downloads = allow_downloads is True
        self.allow_private_hosts = allow_private_hosts is True
        self.allowed_domains = frozenset(str(d).strip().lower().strip(".") for d in (allowed_domains or ())
                                         if str(d).strip() and str(d).strip() not in ("*", "."))
        self.approver = approver
        home = os.path.expanduser("~")
        self.profile_dir = profile_dir or os.path.join(home, DEFAULT_PROFILE_SUBDIR)
        self.screenshot_dir = screenshot_dir or os.path.join(self.profile_dir + "-screenshots")
        self.download_dir = download_dir
        self.headless = headless is not False
        self.no_sandbox = no_sandbox is True
        self.chrome_path = chrome_path
        self.max_text_chars = max(200, min(int(max_text_chars), 200000))
        self.max_elements = max(1, min(int(max_elements), 1000))
        self.max_tabs = max(1, min(int(max_tabs), 20))
        self.max_type_chars = max(1, min(int(max_type_chars), 20000))
        self.max_url_chars = max(64, min(int(max_url_chars), 8192))
        self.max_screenshot_bytes = max(1024, min(int(max_screenshot_bytes), 64 * 1024 * 1024))
        self.max_ws_message_bytes = max(65536, min(int(max_ws_message_bytes), 64 * 1024 * 1024))
        self.cdp_timeout = cdp_timeout
        self.nav_timeout = nav_timeout
        self.nav_per_minute = max(1, int(nav_per_minute))
        self.draft_ttl_seconds = draft_ttl_seconds

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_BROWSER_ENABLED=1, TARA_BROWSER_WRITES=1, TARA_BROWSER_DOMAINS=a.com,b.org,
        TARA_BROWSER_PROFILE=/path. Nothing else is read from the environment."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_BROWSER_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_BROWSER_WRITES") == "1")
        kw.setdefault("allowed_domains", [d for d in env.get("TARA_BROWSER_DOMAINS", "").split(",") if d.strip()])
        if env.get("TARA_BROWSER_PROFILE"):
            kw.setdefault("profile_dir", env["TARA_BROWSER_PROFILE"])
        return cls(**kw)

    def __repr__(self):
        return "BrowserConfig(enabled=%r, writes_enabled=%r, allowed_domains=%d, allow_downloads=%r)" % (
            self.enabled, self.writes_enabled, len(self.allowed_domains), self.allow_downloads)
