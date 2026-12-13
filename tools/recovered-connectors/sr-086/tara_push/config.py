"""Configuration. Everything is off by default. Only allow-listed hosts are ever contacted."""
import ipaddress
import os
import re
from urllib.parse import urlsplit

BACKENDS = ("ntfy", "unifiedpush", "gotify", "fcm")
DEFAULT_LABELS = {"approval": "approval needed", "reminder": "reminder", "routine": "routine finished",
                  "security": "security alert", "digest": "updates", "system": "system notice",
                  "message": "new message"}
CLOUD_SUFFIXES = ("ntfy.sh", "googleapis.com", "firebaseio.com", "gotify.net")
_HOST_RE = re.compile(r"^(?=.{1,253}$)[a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?)*$")
_TOPIC = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_LABEL = re.compile(r"^[A-Za-z0-9 ,.:'\-]{1,40}$")
_HHMM = re.compile(r"^([01]\d|2[0-3]):([0-5]\d)$")


def norm_host(h):
    return (h or "").strip().lower().rstrip(".").strip("[]")


def is_private_host(host):
    """True for hosts that are not on the public internet: private/CGNAT (Tailscale 100.64/10) IPs, loopback,
    *.ts.net, *.local, *.lan, *.internal and single-label names (MagicDNS)."""
    h = norm_host(host)
    try:
        return not ipaddress.ip_address(h).is_global
    except ValueError:
        pass
    return h == "localhost" or "." not in h or h.endswith((".ts.net", ".local", ".lan", ".internal", ".localhost", ".home.arpa"))


def is_cloud_host(host):
    h = norm_host(host)
    return any(h == s or h.endswith("." + s) for s in CLOUD_SUFFIXES)


def parse_hhmm(s):
    m = _HHMM.match(s) if isinstance(s, str) else None
    if not m:
        raise ValueError("time must be HH:MM (24h)")
    return int(m.group(1)) * 60 + int(m.group(2))


def check_url(url, what, allow_insecure_http, allow_path=True):
    """Returns the parsed URL. https always; http only when allow_insecure_http and the host is private."""
    if not isinstance(url, str) or len(url) > 500:
        raise ValueError("%s must be a URL string" % what)
    u = urlsplit(url)
    try:
        port = u.port
    except ValueError:
        raise ValueError("%s has an invalid port" % what) from None
    host = norm_host(u.hostname)
    if u.scheme not in ("http", "https") or not host or not _HOST_RE.match(host) and not _is_ip(host):
        raise ValueError("%s must be an http(s) URL with a valid host" % what)
    if u.username or u.password or u.query or u.fragment:
        raise ValueError("%s must not contain userinfo, query or fragment" % what)
    if not allow_path and u.path not in ("", "/"):
        raise ValueError("%s must not have a path" % what)
    if u.scheme == "http" and not (allow_insecure_http and is_private_host(host)):
        raise ValueError("%s must be https (plain http only for private hosts with allow_insecure_http=True)" % what)
    if port is not None and not 1 <= port <= 65535:
        raise ValueError("%s has an invalid port" % what)
    return u


def _is_ip(host):
    try:
        ipaddress.ip_address(host)
        return True
    except ValueError:
        return False


class PushConfig:
    """enabled and writes_enabled must both be exactly True before anything is sent (two switches on purpose).

    server_url: ntfy/gotify base URL, or for unifiedpush the full endpoint URL (the endpoint IS a capability: it is
    treated as a secret and never logged). allowed_hosts is required and must contain the server host. Public
    (non-private) hosts need allow_cloud=True; fcm is a Google cloud service and also needs allow_cloud=True.
    quiet_hours: ("22:00", "07:00") or None; local time from utc_offset_minutes or timezone (IANA name).
    approval_ui_base: base URL of the LOCAL approval UI; notifications only ever link to base/<ref> (view only).
    log_path: SQLite file (created chmod 600) or ":memory:". The log never stores notification text.
    """

    def __init__(self, enabled=False, writes_enabled=False, backend="ntfy", server_url=None, topic=None,
                 allowed_hosts=(), allow_insecure_http=False, allow_cloud=False, token_env="TARA_PUSH_TOKEN",
                 token_file=None, quiet_hours=None, utc_offset_minutes=None, timezone=None,
                 quiet_bypass_priority=5, max_per_hour=20, max_per_day=100, dedup_window_s=3600,
                 digest_enabled=True, digest_below_priority=2, digest_max_items=50, digest_show_counts=True,
                 max_pending=200, timeout=10, max_retries=2, backoff_base=1.0, backoff_max=30.0,
                 max_retry_wait=30.0, max_response_bytes=65536, approval_ui_base=None, approval_ttl=600,
                 draft_ttl=3600, max_drafts=50, max_title_chars=80, max_body_chars=500,
                 category_labels=None, allowed_categories=None, log_path=":memory:", log_retention_days=30,
                 max_log_rows=5000):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        if backend not in BACKENDS:
            raise ValueError("backend must be one of %s" % ", ".join(BACKENDS))
        self.backend = backend
        self.allow_insecure_http = allow_insecure_http is True
        self.allow_cloud = allow_cloud is True
        hosts = []
        for h in allowed_hosts or ():
            n = norm_host(h) if isinstance(h, str) else ""
            if not n or not (_HOST_RE.match(n) or _is_ip(n)):
                raise ValueError("invalid allowed host: %r" % (h,))
            hosts.append(n)
        self.allowed_hosts = frozenset(hosts)
        self.server_url, self.topic = server_url, topic
        if server_url is not None:
            u = check_url(server_url, "server_url", self.allow_insecure_http, allow_path=(backend == "unifiedpush"))
            host = norm_host(u.hostname)
            if host not in self.allowed_hosts:
                raise ValueError("server host must be listed in allowed_hosts")
            if (not is_private_host(host) or is_cloud_host(host)) and not self.allow_cloud:
                raise ValueError("server host is not private/self-hosted: set allow_cloud=True to acknowledge that a "
                                 "third party can see the notifications")
            self.server_host = host
        else:
            self.server_host = None
        if backend == "fcm" and not self.allow_cloud:
            raise ValueError("fcm is a Google cloud service: set allow_cloud=True to select it")
        if topic is not None and not (isinstance(topic, str) and _TOPIC.match(topic)):
            raise ValueError("topic must be 1-64 chars of letters, digits, _ or -")
        self.token_env, self.token_file = token_env, token_file
        self.quiet_minutes = None
        if quiet_hours is not None:
            s, e = parse_hhmm(quiet_hours[0]), parse_hhmm(quiet_hours[1])
            if s == e:
                raise ValueError("quiet_hours start and end must differ")
            self.quiet_minutes = (s, e)
        self.quiet_hours = tuple(quiet_hours) if quiet_hours else None
        if utc_offset_minutes is not None and not -720 <= int(utc_offset_minutes) <= 840:
            raise ValueError("utc_offset_minutes out of range")
        self.utc_offset_minutes = None if utc_offset_minutes is None else int(utc_offset_minutes)
        self.timezone = timezone
        if timezone is not None and self.utc_offset_minutes is None:
            from zoneinfo import ZoneInfo
            try:
                ZoneInfo(timezone)
            except Exception:
                raise ValueError("unknown timezone") from None
        self.quiet_bypass_priority = max(1, min(int(quiet_bypass_priority), 6))   # 6 = nothing bypasses
        self.max_per_hour = max(1, min(int(max_per_hour), 1000))
        self.max_per_day = max(1, min(int(max_per_day), 10000))
        self.dedup_window_s = max(0, int(dedup_window_s))
        self.digest_enabled = digest_enabled is True
        self.digest_below_priority = max(0, min(int(digest_below_priority), 5))
        self.digest_max_items = max(1, min(int(digest_max_items), 500))
        self.digest_show_counts = digest_show_counts is True
        self.max_pending = max(1, min(int(max_pending), 5000))
        self.timeout = max(1, min(int(timeout), 60))
        self.max_retries = max(0, min(int(max_retries), 5))
        self.backoff_base = max(0.0, float(backoff_base))
        self.backoff_max = max(0.0, float(backoff_max))
        self.max_retry_wait = max(0.0, float(max_retry_wait))
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 1048576))
        self.approval_ui_base = None
        if approval_ui_base is not None:
            u = check_url(approval_ui_base, "approval_ui_base", self.allow_insecure_http)
            self.approval_ui_base = approval_ui_base.rstrip("/")
        self.approval_ttl = max(1, min(int(approval_ttl), 600))
        self.draft_ttl = max(60, int(draft_ttl))
        self.max_drafts = max(1, min(int(max_drafts), 500))
        self.max_title_chars = max(10, min(int(max_title_chars), 200))
        self.max_body_chars = max(20, min(int(max_body_chars), 2000))
        labels = dict(DEFAULT_LABELS)
        for k, v in (category_labels or {}).items():
            if not (isinstance(k, str) and re.match(r"^[a-z][a-z0-9_\-]{0,31}$", k) and isinstance(v, str) and _LABEL.match(v)):
                raise ValueError("invalid category label for %r" % (k,))
            labels[k] = v
        self.category_labels = labels
        cats = set(allowed_categories) if allowed_categories is not None else set(labels)
        if not cats <= set(labels):
            raise ValueError("every allowed category needs a label")
        self.allowed_categories = frozenset(cats)
        self.log_path = log_path
        self.log_retention_days = max(1, int(log_retention_days))
        self.max_log_rows = max(10, min(int(max_log_rows), 100000))

    def secrets(self):
        """Strings that must never appear in logs or errors (topic, endpoint, tokens are added by the sender)."""
        out = []
        if self.topic:
            out.append(self.topic)
        if self.backend == "unifiedpush" and self.server_url:
            out.append(self.server_url)
            out.extend(p for p in urlsplit(self.server_url).path.split("/") if len(p) >= 4)
        return out

    def click_url(self, ref):
        if not self.approval_ui_base:
            return None
        return self.approval_ui_base + ("/" + ref if ref else "")

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_PUSH_ENABLED=1, TARA_PUSH_WRITES=1, TARA_PUSH_BACKEND, TARA_PUSH_SERVER, TARA_PUSH_TOPIC,
        TARA_PUSH_HOSTS=a,b, TARA_PUSH_TOKEN_FILE, TARA_PUSH_UI_BASE, TARA_PUSH_LOG. The token itself comes from
        TARA_PUSH_TOKEN or the chmod-600 token file at send time."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_PUSH_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_PUSH_WRITES") == "1")
        for key, arg in (("TARA_PUSH_BACKEND", "backend"), ("TARA_PUSH_SERVER", "server_url"), ("TARA_PUSH_TOPIC", "topic"),
                         ("TARA_PUSH_TOKEN_FILE", "token_file"), ("TARA_PUSH_UI_BASE", "approval_ui_base"),
                         ("TARA_PUSH_LOG", "log_path")):
            if env.get(key):
                kw.setdefault(arg, env[key])
        hosts = [h for h in env.get("TARA_PUSH_HOSTS", "").replace(" ", "").split(",") if h]
        kw.setdefault("allowed_hosts", hosts)
        return cls(**kw)
