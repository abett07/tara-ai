"""Configuration. Everything is off by default. Only allow-listed domains are ever contacted."""
import ipaddress
import os
import re

DEFAULT_UA = "TaraShoppingResearch/0.1 (read-only product research; local use; no tracking)"
_UA_OK = re.compile(r"^[\x20-\x7e]{8,200}$")
_HOST_RE = re.compile(r"^(?=.{1,253}$)([a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9\-]{1,62}$")
_BLOCKED_SUFFIX = (".local", ".localhost", ".internal", ".lan", ".home", ".corp", ".intranet", ".test", ".invalid")


def valid_domain(name):
    """A public-looking DNS name: not an IP literal, not single-label, not a local-network suffix."""
    if not isinstance(name, str):
        return False
    n = name.strip().lower().rstrip(".")
    try:
        ipaddress.ip_address(n.strip("[]"))
        return False
    except ValueError:
        pass
    return bool(_HOST_RE.match(n)) and not n.endswith(_BLOCKED_SUFFIX) and n != "localhost"


class ShoppingConfig:
    """enabled must be exactly True. allowed_domains is required: a domain d allows d and *.d (not "evild").

    robots.txt is always honored and cannot be switched off. There is no cookie jar and no login support.
    history_path: SQLite file (created chmod 600) or ":memory:" (default, nothing persisted).
    """

    def __init__(self, enabled=False, allowed_domains=(), user_agent=DEFAULT_UA, min_interval=2.0,
                 max_crawl_delay=30.0, timeout=20, max_retries=2, max_retry_wait=30.0, max_redirects=3,
                 max_response_bytes=1500000, max_robots_bytes=200000, robots_ttl=3600, cache_ttl=300,
                 cache_entries=50, max_offers_per_page=20, max_text_chars=200, max_urls_per_call=10,
                 history_path=":memory:", history_enabled=True, history_retention_days=365,
                 history_dedupe_seconds=3600, max_history_rows=500):
        self.enabled = enabled is True
        doms = []
        for d in allowed_domains or ():
            if not valid_domain(d):
                raise ValueError("invalid allowed domain: %r" % (d,))
            doms.append(d.strip().lower().rstrip("."))
        self.allowed_domains = frozenset(doms)
        if not isinstance(user_agent, str) or not _UA_OK.match(user_agent):
            raise ValueError("user_agent must be 8-200 printable ASCII characters")
        self.user_agent = user_agent
        self.min_interval = max(0.5, float(min_interval))     # never faster than 2 requests/second per host
        self.max_crawl_delay = max(0.0, float(max_crawl_delay))
        self.timeout = max(1, min(int(timeout), 60))
        self.max_retries = max(0, min(int(max_retries), 5))
        self.max_retry_wait = max(0.0, float(max_retry_wait))
        self.max_redirects = max(0, min(int(max_redirects), 5))
        self.max_response_bytes = max(10000, min(int(max_response_bytes), 8 * 1024 * 1024))
        self.max_robots_bytes = max(1000, min(int(max_robots_bytes), 500000))
        self.robots_ttl, self.cache_ttl = max(0, int(robots_ttl)), max(0, int(cache_ttl))
        self.cache_entries = max(0, min(int(cache_entries), 500))
        self.max_offers_per_page = max(1, min(int(max_offers_per_page), 50))
        self.max_text_chars = max(20, min(int(max_text_chars), 1000))
        self.max_urls_per_call = max(1, min(int(max_urls_per_call), 25))
        self.history_path = history_path
        self.history_enabled = history_enabled is True
        self.history_retention_days = max(1, int(history_retention_days))
        self.history_dedupe_seconds = max(0, int(history_dedupe_seconds))
        self.max_history_rows = max(10, min(int(max_history_rows), 5000))

    def host_allowed(self, host):
        h = (host or "").lower().rstrip(".")
        return any(h == d or h.endswith("." + d) for d in self.allowed_domains)

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_SHOPPING_ENABLED=1, TARA_SHOPPING_DOMAINS=a.com,b.com, TARA_SHOPPING_HISTORY=/path/file.db"""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_SHOPPING_ENABLED") == "1")
        doms = [d for d in env.get("TARA_SHOPPING_DOMAINS", "").replace(" ", "").split(",") if d]
        kw.setdefault("allowed_domains", doms)
        if env.get("TARA_SHOPPING_HISTORY"):
            kw.setdefault("history_path", env["TARA_SHOPPING_HISTORY"])
        return cls(**kw)

    def __repr__(self):
        return "ShoppingConfig(enabled=%r, domains=%d)" % (self.enabled, len(self.allowed_domains))
