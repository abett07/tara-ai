"""Configuration for both halves. Everything is off by default.

RelayConfig  - runs on the Mac (reads a snapshot of chat.db, runs osascript). Binds ONLY to loopback or a Tailscale
               address; refuses 0.0.0.0, public addresses and host names.
ClientConfig - runs on the Linux laptop / Raspberry Pi / phone-side T.A.R.A. host; talks to the relay.
Sending needs enabled=True AND writes_enabled=True (each literal True) on BOTH sides, an allow-listed recipient on
BOTH sides, and the user's approval of the exact draft."""
import ipaddress
import os
import re
import stat

from .errors import AuthRequired

_EMAIL = re.compile(r"^[A-Za-z0-9._%+\-]{1,64}@[A-Za-z0-9\-]{1,63}(?:\.[A-Za-z0-9\-]{1,63})*\.[A-Za-z]{2,24}$")
_PHONE = re.compile(r"^\+\d{8,15}$")
_TS_V4 = ipaddress.ip_network("100.64.0.0/10")
_TS_V6 = ipaddress.ip_network("fd7a:115c:a1e0::/48")
MIN_TOKEN_CHARS = 24


def normalize_handle(value):
    """Phone numbers must carry an explicit country code ('+1 (555) 123-4567' -> '+15551234567'); e-mail
    addresses are lower-cased. Anything else raises ValueError (no guessing, no group chats)."""
    if not isinstance(value, str):
        raise ValueError("handle must be a string")
    v = value.strip(" ")
    if "@" in v:
        if not _EMAIL.fullmatch(v):
            raise ValueError("invalid e-mail handle")
        return v.lower()
    digits = re.sub(r"[ ().\-]", "", v)
    if not _PHONE.fullmatch(digits):
        raise ValueError("invalid phone handle (need +, country code, 8-15 digits)")
    return digits


def _handles(values):
    return frozenset(normalize_handle(v) for v in (values or ()))


def is_private_address(host):
    """True for loopback and Tailscale (100.64.0.0/10, fd7a:115c:a1e0::/48) IP literals."""
    try:
        ip = ipaddress.ip_address(host)
    except (ValueError, TypeError):
        return False
    if ip.is_loopback:
        return True
    return ip in (_TS_V4 if ip.version == 4 else _TS_V6)


def check_token(tok):
    """Reject weak or malformed bearer tokens (the value is never echoed)."""
    if not isinstance(tok, str) or len(tok.strip()) < MIN_TOKEN_CHARS:
        raise AuthRequired("token missing or shorter than %d characters" % MIN_TOKEN_CHARS)
    tok = tok.strip()
    if re.search(r"\s", tok) or not tok.isascii():
        raise AuthRequired("token has invalid characters")
    return tok


class RelayConfig:
    """Mac side. enabled / writes_enabled / read_all_chats must be exactly True.

    db_path: path of chat.db (needs Full Disk Access for the process that runs the relay).
    allowed_handles: phones/e-mails that may be SENT to, and (unless read_all_chats) the only participants whose
      chats can be read. A chat is visible only if EVERY participant is allow-listed. Empty = nothing (fail closed).
    bind_host: loopback or Tailscale IP literal only. token_provider: callable returning the bearer token.
    """

    def __init__(self, enabled=False, writes_enabled=False, db_path=None, bind_host="127.0.0.1", port=8765,
                 token_provider=None, allowed_handles=(), read_all_chats=False, send_per_minute=3,
                 send_per_recipient_per_day=10, send_per_day=50, request_per_minute=120, bad_auth_per_minute=10,
                 max_text_chars=2000, max_results=50, max_total_chars=30000, max_body_bytes=16384,
                 max_db_bytes=4 * 1024 ** 3, snapshot_ttl=15, snapshot_dir=None, scan_limit=5000,
                 max_attr_bytes=262144, max_request_age=600, osascript_timeout=20, osascript_path="/usr/bin/osascript"):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.read_all_chats = read_all_chats is True
        self.db_path = db_path
        if not isinstance(bind_host, str) or not is_private_address(bind_host):
            raise ValueError("bind_host must be a loopback or Tailscale IP address (never 0.0.0.0 or a public address)")
        if not isinstance(port, int) or isinstance(port, bool) or not 0 <= port <= 65535:
            raise ValueError("invalid port")
        self.bind_host, self.port = bind_host, port
        self.token_provider = token_provider
        self.allowed_handles = _handles(allowed_handles)
        self.send_per_minute = max(1, int(send_per_minute))
        self.send_per_recipient_per_day = max(1, int(send_per_recipient_per_day))
        self.send_per_day = max(1, int(send_per_day))
        self.request_per_minute = max(1, int(request_per_minute))
        self.bad_auth_per_minute = max(1, int(bad_auth_per_minute))
        self.max_text_chars = max(1, min(int(max_text_chars), 20000))
        self.max_results = max(1, min(int(max_results), 100))
        self.max_total_chars = max(1000, int(max_total_chars))
        self.max_body_bytes = max(1024, min(int(max_body_bytes), 1024 * 1024))
        self.max_db_bytes = max(1024, int(max_db_bytes))
        self.snapshot_ttl = max(0, int(snapshot_ttl))
        self.snapshot_dir = snapshot_dir
        self.scan_limit = max(100, min(int(scan_limit), 100000))
        self.max_attr_bytes = max(1024, int(max_attr_bytes))
        self.max_request_age = max(30, min(int(max_request_age), 600))
        self.osascript_timeout = max(1, min(int(osascript_timeout), 120))
        if not isinstance(osascript_path, str) or not osascript_path.startswith("/"):
            raise ValueError("osascript_path must be absolute")
        self.osascript_path = osascript_path

    def handle_allowed(self, handle):
        return handle in self.allowed_handles

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_IMESSAGE_ENABLED=1, _WRITES=1, _READ_ALL=1, _DB, _BIND, _PORT, _ALLOWED (comma list). The token
        comes lazily from TARA_IMESSAGE_RELAY_TOKEN or the chmod-600 file named by TARA_IMESSAGE_RELAY_TOKEN_FILE."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_IMESSAGE_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_IMESSAGE_WRITES") == "1")
        kw.setdefault("read_all_chats", env.get("TARA_IMESSAGE_READ_ALL") == "1")
        kw.setdefault("db_path", env.get("TARA_IMESSAGE_DB") or os.path.expanduser("~/Library/Messages/chat.db"))
        if env.get("TARA_IMESSAGE_BIND"):
            kw.setdefault("bind_host", env["TARA_IMESSAGE_BIND"])
        if env.get("TARA_IMESSAGE_PORT"):
            kw.setdefault("port", int(env["TARA_IMESSAGE_PORT"]))
        kw.setdefault("allowed_handles", [x for x in env.get("TARA_IMESSAGE_ALLOWED", "").split(",") if x.strip()])
        kw.setdefault("token_provider", token_provider_from_env(env))
        return cls(**kw)

    def __repr__(self):
        return "RelayConfig(enabled=%r, writes_enabled=%r, bind=%s:%s, token=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.bind_host, self.port)


def _check_relay_url(url):
    from urllib.parse import urlsplit
    try:
        u = urlsplit(url)
        port = u.port
    except ValueError:
        raise ValueError("invalid relay_url") from None
    host = (u.hostname or "").lower()
    if u.scheme != "http" or u.username or u.password or u.path not in ("", "/") or u.query or u.fragment:
        raise ValueError("relay_url must look like http://100.x.y.z:8765 (Tailscale encrypts the hop)")
    if not (is_private_address(host) or (host.endswith(".ts.net") and re.match(r"^[a-z0-9.\-]+$", host))):
        raise ValueError("relay_url host must be a Tailscale address, a .ts.net name or loopback")
    return host, port or 80


class ClientConfig:
    """Linux side. enabled / writes_enabled must be exactly True."""

    def __init__(self, enabled=False, writes_enabled=False, relay_url=None, token_provider=None, approver=None,
                 allowed_handles=(), send_per_minute=3, send_per_recipient_per_day=10, send_per_day=50,
                 max_text_chars=2000, timeout=20, max_retries=2, base_delay=0.5, max_response_bytes=1024 * 1024,
                 max_results=50, max_total_chars=30000, max_drafts=100, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.relay_host = self.relay_port = None
        if relay_url is not None:
            self.relay_host, self.relay_port = _check_relay_url(relay_url)
        self.relay_url = relay_url.rstrip("/") if relay_url else None
        self.token_provider, self.approver = token_provider, approver
        self.allowed_handles = _handles(allowed_handles)
        self.send_per_minute = max(1, int(send_per_minute))
        self.send_per_recipient_per_day = max(1, int(send_per_recipient_per_day))
        self.send_per_day = max(1, int(send_per_day))
        self.max_text_chars = max(1, min(int(max_text_chars), 20000))
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.max_results = max(1, min(int(max_results), 100))
        self.max_total_chars = max(1000, int(max_total_chars))
        self.max_drafts = max(1, int(max_drafts))
        self.draft_ttl_seconds = draft_ttl_seconds

    def handle_allowed(self, handle):
        return handle in self.allowed_handles

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_IMESSAGE_ENABLED=1, _WRITES=1, _RELAY_URL, _ALLOWED; token as for the relay."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_IMESSAGE_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_IMESSAGE_WRITES") == "1")
        if env.get("TARA_IMESSAGE_RELAY_URL"):
            kw.setdefault("relay_url", env["TARA_IMESSAGE_RELAY_URL"])
        kw.setdefault("allowed_handles", [x for x in env.get("TARA_IMESSAGE_ALLOWED", "").split(",") if x.strip()])
        kw.setdefault("token_provider", token_provider_from_env(env))
        return cls(**kw)

    def __repr__(self):
        return "ClientConfig(enabled=%r, writes_enabled=%r, relay=%s, token=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.relay_host)


def env_provider(environ=None, name="TARA_IMESSAGE_RELAY_TOKEN"):
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider


def file_provider(path):
    """Read a secret from a local file only its owner can access (chmod 600). Refuses symlinks, non-regular
    files, files readable by group/other, files owned by someone else and files over 4 KB."""
    def provider():
        try:
            st = os.lstat(path)
        except OSError:
            raise AuthRequired("secret file not readable") from None
        if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode):
            raise AuthRequired("secret file must be a regular file")
        if st.st_mode & 0o077:
            raise AuthRequired("secret file permissions too open (chmod 600)")
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            raise AuthRequired("secret file is not owned by the current user")
        if st.st_size > 4096:
            raise AuthRequired("secret file too large")
        try:
            with open(path, "r", encoding="utf-8") as f:
                return f.read().strip()
        except (OSError, UnicodeDecodeError):
            raise AuthRequired("secret file not readable") from None
    return provider


def token_provider_from_env(env):
    path = env.get("TARA_IMESSAGE_RELAY_TOKEN_FILE")
    return file_provider(path) if path else env_provider(env, "TARA_IMESSAGE_RELAY_TOKEN")
